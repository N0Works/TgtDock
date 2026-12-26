/* SPDX-License-Identifier: GPL-2.0-only */
/* TgtDock contributors, 2026-12-25 UTC. Included only in TGT's rdwr backend. */
#include <pthread.h>
#include <sys/file.h>
#include <sys/sysmacros.h>
#include <sys/statvfs.h>
#include "crc32c.h"

#define TD_MAX_WRITE (16U << 20)
#define TD_REPEAT 6

/* Native little-endian Linux/amd64 format. No stored path is ever opened. */
struct td_identity {
	uint64_t dev, ino, size, born_sec, born_nsec;
	char path[128];
};
struct td_record {
	uint64_t offset, length, journal_dev, journal_ino;
	uint32_t version, op, bytes, count, crc, reserved;
	char disk[32];
	struct td_identity prefix[];
};

static int td_identity(struct td_piece *p, struct td_identity *id)
{
	struct statx x;
	if (!td_valid(p) || statx(p->fd, "", AT_EMPTY_PATH, STATX_BASIC_STATS | STATX_BTIME, &x) ||
	    x.stx_uid != geteuid() || strlen(p->path) >= sizeof(id->path))
		return -1;
	memset(id, 0, sizeof(*id));
	id->dev = makedev(x.stx_dev_major, x.stx_dev_minor);
	id->ino = x.stx_ino;
	id->size = x.stx_size;
	if (x.stx_mask & STATX_BTIME) {
		id->born_sec = x.stx_btime.tv_sec;
		id->born_nsec = x.stx_btime.tv_nsec;
	} else {
		/* Older tmpfs kernels have no birth time. Bind to this volatile superblock. */
		struct statfs fs;
		if (fstatfs(p->fd, &fs) || fs.f_type != TMPFS_MAGIC)
			return -1;
		memcpy(&id->born_sec, &fs.f_fsid, sizeof(fs.f_fsid));
		id->born_nsec = UINT64_MAX;
	}
	strcpy(id->path, p->path);
	return 0;
}

static int td_directory(struct bs_rdwr_info *r, const char *manifest)
{
	const char *key;
	char parent[128];
	struct stat dir, image;
	if (strncmp(manifest, "/tmp/tgtdock/", 13))
		return -1;
	key = manifest + 13;
	if (strspn(key, "0123456789abcdef") != 32 ||
	    strcmp(key + 32, ".parts") || strlen(r->parts[0].path) >= sizeof(parent))
		return -1;
	strcpy(parent, r->parts[0].path);
	*strrchr(parent, '/') = 0;
	snprintf(r->redo, sizeof(r->redo), ".redo-%.32s", key);
	r->dirfd = open(parent, O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC | O_RDONLY);
	if (r->dirfd < 0 || fstat(r->dirfd, &dir) || dir.st_uid != geteuid() || (dir.st_mode & 077) ||
	    fstat(r->parts[0].fd, &image) || dir.st_dev != image.st_dev || !td_valid(&r->parts[0]))
		return -1;
	return 0;
}

static int td_pending(struct bs_rdwr_info *r)
{
	struct stat st;
	return !fstatat(r->dirfd, r->redo, &st, AT_SYMLINK_NOFOLLOW) || errno != ENOENT;
}

static int td_crosses(struct bs_rdwr_info *r, uint64_t offset, uint64_t length)
{
	struct td_piece *p = td_find(r, offset);
	return p && length > p->end - offset;
}

/* The head of the per-LUN work queue cannot pass an earlier barrier. */
static int td_barrier(struct scsi_cmd *cmd)
{
	struct bs_rdwr_info *r = bs_rdwr_priv(cmd->dev);
	switch (cmd->scb[0]) {
	case READ_6: case READ_10: case READ_12: case READ_16:
		return 0;
	case WRITE_6: case WRITE_10: case WRITE_12: case WRITE_16:
		return (cmd->scb[0] != WRITE_6 && (cmd->scb[1] & 8)) ||
			td_crosses(r, cmd->offset, scsi_get_out_edtl(cmd));
	default:
		return 1;
	}
}

static size_t td_header_size(unsigned count)
{
	return sizeof(struct td_record) + count * sizeof(struct td_identity);
}

static uint32_t td_crc(struct td_record *h, const void *data)
{
	uint32_t crc;
	h->crc = 0;
	crc = crc32c(~0U, h, td_header_size(h->count));
	return h->bytes ? crc32c(crc, data, h->bytes) : crc;
}

static int td_shape(struct bs_rdwr_info *r, struct td_record *h)
{
	if (h->version != 1 || h->reserved || !h->count || h->count > r->count ||
	    memcmp(h->disk, r->redo + 6, 32) || !h->length || h->offset > r->size ||
	    h->length > r->size - h->offset || ((h->offset | h->length) & 511) ||
	    !td_crosses(r, h->offset, h->length) ||
	    td_find(r, h->offset + h->length - 1) != &r->parts[h->count-1])
		return -1;
	switch (h->op) {
	case TD_WRITE:
		return h->length <= TD_MAX_WRITE && h->bytes == h->length ? 0 : -1;
	case TD_UNMAP:
		return h->bytes ? -1 : 0;
	case TD_REPEAT:
		return (h->bytes == 512 || h->bytes == 4096) && !((h->length | h->offset) % h->bytes) ? 0 : -1;
	default:
		return -1;
	}
}

static int td_preflight(struct bs_rdwr_info *r, struct td_record *h, int replay)
{
	struct td_identity id;
	struct statvfs fs;
	uint64_t end = h->offset + h->length;
	unsigned i, j, n = 0;
	struct budget {uint64_t dev, needed, free;} *v;
	int rc = -1;
	v = calloc(h->count, sizeof(*v));
	if (!v)
		return -1;
	for (i = 0; i < h->count; i++) {
		struct td_piece *p = &r->parts[i];
		if (td_identity(p, &id) || (replay && memcmp(&id, &h->prefix[i], sizeof(id))))
			goto out;
		if (replay)
			continue;
		h->prefix[i] = id;
		if (i && p->end <= h->offset)
			continue;
		for (j = 0; j < n && v[j].dev != id.dev; j++) {}
		if (j == n) {
			if (fstatvfs(p->fd, &fs) || !fs.f_frsize || fs.f_bavail > UINT64_MAX / fs.f_frsize)
				goto out;
			v[n].dev = id.dev;
			v[n++].free = fs.f_bavail * fs.f_frsize;
		}
		if (!i)
			v[j].needed += td_header_size(h->count) + h->bytes + 4096;
		if (p->end > h->offset && h->op != TD_UNMAP)
			v[j].needed += min_t(uint64_t, p->end, end) - max_t(uint64_t, p->start, h->offset) + 4096;
		if (v[j].free < v[j].needed) {
			free(v);
			return td_failure(r, p, h->op == TD_UNMAP ? TD_UNMAP : TD_WRITE, ENOSPC);
		}
	}
	rc = 0;
out:
	free(v);
	return rc;
}

static int td_same_log(struct bs_rdwr_info *r, int fd, struct td_record *h)
{
	struct stat st, path;
	return !fstat(fd, &st) && !fstatat(r->dirfd, r->redo, &path, AT_SYMLINK_NOFOLLOW) &&
		S_ISREG(st.st_mode) && st.st_uid == geteuid() && !(st.st_mode & 077) && st.st_nlink == 1 &&
		st.st_dev == path.st_dev && st.st_ino == path.st_ino &&
		st.st_dev == h->journal_dev && st.st_ino == h->journal_ino &&
		st.st_size == td_header_size(h->count) + h->bytes;
}

static int td_apply(struct bs_rdwr_info *r, int fd, struct td_record *h, void *data)
{
	uint64_t off = h->offset, left = h->length;
	if (!td_same_log(r, fd, h) || fdatasync(fd) || fsync(r->dirfd) || td_preflight(r, h, 1))
		return -1;
	if (h->op == TD_REPEAT) {
		unsigned char buf[65536];
		unsigned i;
		for (i = 0; i < sizeof(buf); i += h->bytes)
			memcpy(buf + i, data, h->bytes);
		while (left) {
			int n = min_t(uint64_t, sizeof(buf), left);
			if (td_io(r, TD_WRITE, buf, off, n) != n)
				return -1;
			off += n;
			left -= n;
		}
	} else if (td_io(r, h->op, data, off, left) != (int)h->bytes)
		return -1;
	if (td_io(r, TD_SYNC, NULL, h->offset, h->length) || !td_same_log(r, fd, h) ||
	    unlinkat(r->dirfd, r->redo, 0) || fsync(r->dirfd))
		return -1;
	return 0;
}

static int td_boundary(struct bs_rdwr_info *r, unsigned op, void *data, uint64_t offset,
		       uint64_t length, unsigned bytes)
{
	struct td_record *h;
	struct stat st;
	unsigned count;
	size_t size;
	int fd = -1, rc = -1;
	if (!length || offset > r->size || length > r->size - offset ||
	    (op == TD_WRITE && length > TD_MAX_WRITE))
		return -1;
	pthread_mutex_lock(&r->handoff);
	count = td_find(r, offset + length - 1) - r->parts + 1;
	size = td_header_size(count);
	h = calloc(1, size);
	if (!h || r->fenced)
		goto out;
	h->version = 1;
	h->count = count;
	h->offset = offset;
	h->length = length;
	h->op = op;
	h->bytes = bytes;
	memcpy(h->disk, r->redo + 6, 32);
	if ((bytes && !data) || td_shape(r, h) || td_preflight(r, h, 0))
		goto out;
	fd = openat(r->dirfd, r->redo, O_CREAT | O_EXCL | O_RDWR | O_NOFOLLOW | O_CLOEXEC, 0600);
	if (fd < 0) {
		if (td_pending(r))
			r->fenced = 1;
		goto out;
	}
	r->fenced = 1;
	if (flock(fd, LOCK_EX | LOCK_NB) || fstat(fd, &st) || !S_ISREG(st.st_mode) ||
	    st.st_nlink != 1 || st.st_uid != geteuid() || (st.st_mode & 077) || st.st_size)
		goto out;
	h->journal_dev = st.st_dev;
	h->journal_ino = st.st_ino;
	h->crc = td_crc(h, data);
	if (pwrite(fd, h, size, 0) != (ssize_t)size ||
	    (bytes && pwrite(fd, data, bytes, size) != bytes) || td_apply(r, fd, h, data))
		goto out;
	r->fenced = 0;
	rc = 0;
out:
	if (fd >= 0)
		close(fd);
	if (rc && errno != ENOSPC)
		td_failure(r, &r->parts[0], op == TD_UNMAP ? TD_UNMAP : TD_WRITE, EIO);
	free(h);
	pthread_mutex_unlock(&r->handoff);
	return rc;
}

static int td_write(struct bs_rdwr_info *r, void *data, uint64_t offset, uint32_t length)
{
	if (r->split && td_crosses(r, offset, length))
		return td_boundary(r, TD_WRITE, data, offset, length, length) ? -1 : (int)length;
	return td_io(r, TD_WRITE, data, offset, length);
}

static int td_unmap(struct bs_rdwr_info *r, uint64_t offset, uint64_t length)
{
	if (r->split && td_crosses(r, offset, length))
		return td_boundary(r, TD_UNMAP, NULL, offset, length, 0);
	return td_io(r, TD_UNMAP, NULL, offset, length);
}

static int td_unmap_valid(struct bs_rdwr_info *r, struct scsi_cmd *cmd)
{
	uint32_t size = scsi_get_out_edtl(cmd), i;
	uint8_t *buf = scsi_get_out_buffer(cmd);
	unsigned shift = cmd->dev->logical_blk_shift;
	struct td_piece *first = NULL;
	if (cmd->scb[1] || size != get_unaligned_be16(cmd->scb + 7))
		return 0;
	if (!size)
		return 1;
	if (!buf || size < 8 || (size - 8) % 16 || get_unaligned_be16(buf + 2) != size - 8 ||
	    get_unaligned_be16(buf) != size - 2)
		return 0;
	for (i = 8; i < size; i += 16) {
		uint64_t lba = get_unaligned_be64(buf + i), blocks = get_unaligned_be32(buf + i + 8);
		struct td_piece *p;
		if (!blocks)
			continue;
		if (lba > (r->size >> shift) || blocks > (r->size >> shift) - lba)
			return 0;
		p = td_find(r, lba << shift);
		if (!p || !td_valid(p) || (first && first != p) ||
		    (size > 24 && td_crosses(r, lba << shift, blocks << shift)))
			return 0;
		first = p;
	}
	return 1;
}

/* Run before target creation in a separate TGT process, never on the portal loop. */
int td_recover(const char *manifest)
{
	struct bs_rdwr_info r = {.dirfd = -1, .split = true};
	struct td_record head, *h = NULL;
	void *data = NULL;
	size_t size;
	uint32_t crc;
	int fd = -1, rc = 1;
	if (td_manifest(&r, manifest) || td_directory(&r, manifest))
		goto out;
	r.count = r.loaded;
	r.size = r.parts[r.loaded - 1].end;
	fd = openat(r.dirfd, r.redo, O_RDWR | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK);
	if (fd < 0 || flock(fd, LOCK_EX | LOCK_NB) || pread(fd, &head, sizeof(head), 0) != sizeof(head) ||
	    td_shape(&r, &head) || !td_same_log(&r, fd, &head))
		goto out;
	size = td_header_size(head.count);
	h = malloc(size);
	if (!h || pread(fd, h, size, 0) != (ssize_t)size || memcmp(h, &head, sizeof(head)))
		goto out;
	if (h->bytes) {
		data = malloc(h->bytes);
		if (!data || pread(fd, data, h->bytes, size) != h->bytes)
			goto out;
	}
	crc = h->crc;
	if (td_crc(h, data) != crc || td_preflight(&r, h, 1))
		goto out;
	td_tracking(&r, 1);
	rc = td_apply(&r, fd, h, data) != 0;
out:
	if (fd >= 0)
		close(fd);
	free(data);
	free(h);
	td_release(&r);
	return rc;
}
