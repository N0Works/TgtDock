/* SPDX-License-Identifier: GPL-2.0-only */
/* Copyright (c) 2026 TgtDock contributors */
/* Optional change hints for TgtDock. No file I/O in the write path. */
#include <linux/magic.h>
#include <stddef.h>
#include <sys/vfs.h>

struct td_stamp {
	uint64_t inode, size, csec, cnsec, msec, mnsec;
};

struct td_dirty {
	char path[96];
	size_t bytes;
	int changed;
	struct td_stamp before, after;
	unsigned char bits[];
};

static int td_stamp(int fd, struct td_stamp *out)
{
	struct stat st;
	if (fstat(fd, &st) || !S_ISREG(st.st_mode))
		return -1;
	*out = (struct td_stamp){st.st_ino, st.st_size, st.st_ctim.tv_sec,
		st.st_ctim.tv_nsec, st.st_mtim.tv_sec, st.st_mtim.tv_nsec};
	return 0;
}

/* Native-endian cache, not an image format. Match src/incremental.rs. */
static uint64_t td_checksum(const void *data, size_t len)
{
	const unsigned char *p = data;
	uint64_t hash = 14695981039346656037ULL;
	while (len--)
		hash = (hash ^ *p++) * 1099511628211ULL;
	return hash;
}

static struct td_dirty *td_open(int fd, const char *path)
{
	struct td_stamp current;
	struct statfs fs;
	struct td_dirty *map;
	const char *name = path ? strrchr(path, '/') : NULL;
	uint64_t sum;
	size_t bytes, len;
	int old;

	if (!name || strspn(++name, "0123456789abcdef") != 32 ||
	    (strcmp(name + 32, ".raw") && strcmp(name + 32, ".part")) || fstatfs(fd, &fs) ||
	    fs.f_type != BTRFS_SUPER_MAGIC || td_stamp(fd, &current) ||
	    !current.size || current.size > (1ULL << 46))
		return NULL;
	bytes = (current.size + 524287) >> 19;
	map = calloc(1, sizeof(*map) + bytes);
	if (!map)
		return NULL;
	map->bytes = bytes;
	snprintf(map->path, sizeof(map->path), "/config/.tgtdock/dirty-%.32s", name);
	len = 2 * sizeof(current) + bytes;
	old = open(map->path, O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC);
	if (old < 0 || read(old, &sum, sizeof(sum)) != sizeof(sum) ||
	    read(old, (char *)map + offsetof(struct td_dirty, before), len) != (ssize_t)len ||
	    map->before.inode != current.inode || map->before.size != current.size ||
	    memcmp(&map->after, &current, sizeof(current)) ||
	    sum != td_checksum(&map->before, len)) {
		map->before = current;
		memset(map->bits, 0, bytes);
	}
	if (old >= 0)
		close(old);
	return map;
}

static void td_mark(struct td_dirty *map, uint64_t offset, uint64_t len)
{
	uint64_t block, end;
	if (!map || !len || offset >= map->before.size)
		return;
	end = (len > map->before.size - offset ? map->before.size : offset + len) - 1;
	for (block = offset >> 16; block <= (end >> 16); block++)
		__atomic_fetch_or(&map->bits[block >> 3], 1U << (block & 7), __ATOMIC_RELAXED);
	__atomic_store_n(&map->changed, 1, __ATOMIC_RELAXED);
}

static void td_close(struct td_dirty *map, int fd)
{
	char tmp[112];
	uint64_t sum;
	size_t len;
	int out;
	if (!map)
		return;
	if (!map->changed || td_stamp(fd, &map->after))
		goto done;
	len = 2 * sizeof(map->before) + map->bytes;
	sum = td_checksum(&map->before, len);
	snprintf(tmp, sizeof(tmp), "%s.XXXXXX", map->path);
	out = mkstemp(tmp);
	if (out >= 0) {
		int ok = write(out, &sum, sizeof(sum)) == sizeof(sum) &&
			 write(out, (char *)map + offsetof(struct td_dirty, before), len) == (ssize_t)len;
		if (close(out) || !ok || rename(tmp, map->path))
			unlink(tmp);
	}
 done:
	free(map);
}
