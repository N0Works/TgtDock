/* SPDX-License-Identifier: GPL-2.0-only */
/* Copyright (c) 2026 TgtDock contributors */
/* Included by bs_rdwr.c. Map a virtual byte range to pinned backing files.
 * A single RAW disk is the one-extent case and retains TGT's open policy. */
#include <sys/uio.h>

struct td_piece {
	int fd;
	char *path;
	uint64_t start, end;
	struct td_dirty *dirty;
};

static int td_valid(struct td_piece *p)
{
	struct stat image, path;
	return !fstat(p->fd, &image) && !lstat(p->path, &path) &&
		S_ISREG(image.st_mode) && image.st_nlink == 1 &&
		image.st_dev == path.st_dev && image.st_ino == path.st_ino &&
		image.st_size == p->end - p->start;
}

static void td_tracking(struct bs_rdwr_info *r, int enable)
{
	unsigned i;
	for (i = 0; i < r->count; i++) {
		struct td_piece *p = &r->parts[i];
		if (enable)
			p->dirty = td_open(p->fd, p->path);
		else {
			td_close(p->dirty, p->fd);
			p->dirty = NULL;
		}
	}
}

/* Only the event loop touches the unpublished suffix. Published slots never move. */
static void td_discard(struct bs_rdwr_info *r, unsigned keep)
{
	while (r->loaded > keep) {
		struct td_piece *p = &r->parts[--r->loaded];
		close(p->fd);
		free(p->path);
	}
	r->stage[0] = 0;
}

static void td_release(struct bs_rdwr_info *r)
{
	td_tracking(r, 0);
	td_discard(r, 0);
	free(r->parts);
	if (r->dirfd >= 0)
		close(r->dirfd);
}

static int td_attach(struct bs_rdwr_info *r, int fd, const char *path, uint64_t length)
{
	struct td_piece *p = &r->parts[r->loaded];
	p->path = strdup(path);
	if (!p->path) {
		close(fd);
		return -1;
	}
	p->fd = fd;
	p->start = r->loaded ? p[-1].end : 0;
	p->end = p->start + length;
	r->loaded++;
	return 0;
}

/* The private manifest contains generated names, device/inode pairs and lengths.
 * Never open arbitrary paths or create files on behalf of an initiator. */
static int td_manifest(struct bs_rdwr_info *r, const char *name)
{
	char location[49], key[33], path[128];
	unsigned count, i;
	uint64_t total, dev, ino, length;
	struct stat st;
	int fd = open(name, O_RDONLY | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK);
	FILE *in;
	int rc = -1;
	if (fd < 0)
		return -1;
	if (fstat(fd, &st) || !S_ISREG(st.st_mode) || st.st_nlink != 1 ||
	    st.st_uid != geteuid() || st.st_size > (1 << 20) || !(in = fdopen(fd, "r"))) {
		close(fd);
		return -1;
	}
	if (fscanf(in, "TDS1 %u %" SCNu64, &count, &total) != 2 || !count ||
	    count > 4096 || !total || total > (1ULL << 46))
		goto out;
	if (count <= r->count)
		goto out;
	if (!r->parts)
		r->parts = calloc(4096, sizeof(*r->parts));
	if (!r->parts)
		goto out;
	for (i = 0; i < count; i++) {
		if (fscanf(in, " %48[a-zA-Z0-9_-] %32[0-9a-f] %" SCNu64 " %" SCNu64 " %" SCNu64,
			   location, key, &dev, &ino, &length) != 5 || strlen(key) != 32 ||
		    !length || length > (64ULL << 30) || length % (1ULL << 30))
			goto out;
		if (!strcmp(location, "default"))
			snprintf(path, sizeof(path), "/disks/.tgtdock/%s.part", key);
		else
			snprintf(path, sizeof(path), "/disks/%s/.tgtdock/%s.part", location, key);
		if (i < r->count) {
			struct td_piece *p = &r->parts[i];
			if (strcmp(path, p->path) || p->end - p->start != length ||
			    !td_valid(p) || fstat(p->fd, &st) || st.st_dev != dev || st.st_ino != ino)
				goto out;
			continue;
		}
		fd = open(path, O_RDWR | O_LARGEFILE | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK);
		if (fd < 0 || td_attach(r, fd, path, length))
			goto out;
		if (fstat(fd, &st) || st.st_dev != dev || st.st_ino != ino || st.st_uid != geteuid() ||
		    !td_valid(&r->parts[i]))
			goto out;
	}
	if (r->parts[count - 1].end == total && fgetc(in) == '\n' && fgetc(in) == EOF && !ferror(in))
		rc = 0;
out:
	fclose(in);
	return rc;
}

static struct td_piece *td_find(struct bs_rdwr_info *r, uint64_t offset)
{
	unsigned lo = 0, hi = r->count;
	while (lo < hi) {
		unsigned mid = lo + (hi - lo) / 2;
		if (offset < r->parts[mid].end)
			hi = mid;
		else
			lo = mid + 1;
	}
	return lo < r->count ? &r->parts[lo] : NULL;
}

/* ENXIO for SEEK_DATA ends just this piece, not the virtual disk. */
static off_t td_seek(struct bs_rdwr_info *r, uint64_t offset, int whence)
{
	struct td_piece *p = td_find(r, offset);
	off_t at;
	if (!p || (r->split && !td_valid(p))) {
		errno = EIO;
		return -1;
	}
	at = lseek(p->fd, offset - p->start, whence);
	if (at < 0)
		return errno == ENXIO && whence == SEEK_DATA ? (off_t)p->end : -1;
	return at + p->start;
}

enum td_op { TD_READ, TD_WRITE, TD_UNMAP, TD_SYNC, TD_WILLNEED, TD_NOREUSE };

static int td_failure(struct bs_rdwr_info *r, struct td_piece *p, enum td_op op, int error)
{
	static const char *const names[] = { "read", "write", "reclaim", "flush" };
	const char *name = p ? strrchr(p->path, '/') : NULL;
	const char *reason = !error ? "short" : error == ENOSPC || error == EDQUOT ? "space" :
		error == EROFS ? "readonly" : error == EACCES || error == EPERM ? "denied" : "io";
	if (op <= TD_SYNC && name && strspn(name + 1, "0123456789abcdef") == 32 &&
	    (!strcmp(name + 33, ".raw") || !strcmp(name + 33, ".part")))
		td_event(names[op], r->tid, name + 1, reason);
	errno = error ? error : EIO;
	return -1;
}

static int td_io(struct bs_rdwr_info *r, enum td_op op, void *buffer,
		 uint64_t offset, uint64_t length)
{
	uint64_t done = 0;
	struct td_piece *p;
	if (offset > r->size || length > r->size - offset) {
		errno = EINVAL;
		return -1;
	}
	p = td_find(r, offset);
	while (done < length) {
		uint64_t pos = offset + done, local, n;
		ssize_t rc;
		if (!p || (r->split && !td_valid(p)))
			return td_failure(r, p, op, EIO);
		local = pos - p->start;
		n = min_t(uint64_t, length - done, p->end - pos);
		if (op == TD_WRITE || op == TD_UNMAP)
			td_mark(p->dirty, local, n);
		switch (op) {
		case TD_READ:
		case TD_WRITE:
			rc = op == TD_READ ? pread(p->fd, (char *)buffer + done, n, local) :
				pwrite(p->fd, (char *)buffer + done, n, local);
			if (rc != (ssize_t)n)
				return td_failure(r, p, op, rc < 0 ? errno : 0);
			break;
		case TD_UNMAP:
			if (unmap_file_region(p->fd, local, n))
				return td_failure(r, p, op, errno);
			break;
		case TD_SYNC:
			if (fdatasync(p->fd))
				return td_failure(r, p, op, errno);
			break;
		default:
			if (posix_fadvise(p->fd, local, n, op == TD_WILLNEED ? POSIX_FADV_WILLNEED : POSIX_FADV_NOREUSE))
				return -1;
		}
		done += n;
		p++;
	}
	return op == TD_READ || op == TD_WRITE ? (int)done : 0;
}

/* Only a complete, non-waiting read can bypass the worker and its handoff. */
static int td_rdwr_submit(struct scsi_cmd *cmd)
{
	struct bs_rdwr_info *r = bs_rdwr_priv(cmd->dev);
	struct iovec iov;

	if ((cmd->scb[0] != READ_10 && cmd->scb[0] != READ_16) || cmd->scb[1] ||
	    cmd->tl != 4096 || scsi_get_in_edtl(cmd) != 4096 || !scsi_get_in_buffer(cmd) ||
	    r->split || cmd->dev->bsoflags || __atomic_load_n(&r->armed, __ATOMIC_ACQUIRE) ||
	    cmd->offset > r->size || cmd->tl > r->size - cmd->offset)
		return bs_thread_cmd_submit(cmd);

	iov.iov_base = scsi_get_in_buffer(cmd);
	iov.iov_len = cmd->tl;
	if (preadv2(r->parts[0].fd, &iov, 1, cmd->offset, RWF_NOWAIT) != cmd->tl)
		return bs_thread_cmd_submit(cmd);

	scsi_set_result(cmd, SAM_STAT_GOOD);
	return 0;
}
