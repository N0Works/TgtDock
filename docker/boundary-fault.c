/* SPDX-License-Identifier: GPL-2.0-only */
/* Test-only interposer for boundary-test.py. Never link into the backend. */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <linux/fs.h>
#include <stdarg.h>
#include <sys/ioctl.h>
#include <sys/stat.h>
#include <stdio.h>
#include <string.h>
#include <sys/syscall.h>
#include <unistd.h>

/* Points 1..10: header, payload, log sync, directory sync, left, right,
 * both data syncs, unlink, final directory sync. Replay starts at 3. */
static int fault(void)
{
	static _Thread_local unsigned step;
	if (strcmp(program_invocation_short_name, "tgtd"))
		return 0;
	unsigned at;
	char action;
	FILE *f = fopen("/tmp/inject", "r");
	if (!f) {
		step = 0;
		return 0;
	}
	int selected = fscanf(f, "%c%u", &action, &at) == 2 && ++step == at;
	fclose(f);
	if (!selected)
		return 0;
	if (action == 'x')
		_exit(73);
	if (action == 'p') {
		close(open("/tmp/paused", O_CREAT | O_WRONLY, 0600));
		while (!access("/tmp/inject", F_OK))
			usleep(1000);
		return 0;
	}
	errno = action == 'n' ? ENOSPC : EIO;
	return action == 's' ? 1 : -1;
}

/* Stop an offline checksum read, not SQLite or client I/O. */
ssize_t pread64(int fd, void *data, size_t n, off64_t pos)
{
	if (n == (1U << 20) && !strcmp(program_invocation_short_name, "tgtdock") &&
	    !access("/tmp/hold-read", F_OK)) {
		close(open("/tmp/reading", O_CREAT | O_WRONLY, 0600));
		while (!access("/tmp/hold-read", F_OK))
			usleep(1000);
	}
	return syscall(SYS_pread64, fd, data, n, pos);
}

ssize_t pwrite64(int fd, const void *data, size_t n, off64_t pos)
{
	int rc = fault();
	return rc < 0 ? -1 : syscall(SYS_pwrite64, fd, data, rc ? n / 2 : n, pos);
}

int fdatasync(int fd)
{
	return fault() ? -1 : syscall(SYS_fdatasync, fd);
}

int fsync(int fd)
{
	return fault() ? -1 : syscall(SYS_fsync, fd);
}

/* Only snapshot-test.py opts in to this sparse clone stand-in. The production
 * backend has no copy fallback. Stop after the syscall, before SQLite commit. */
static int armed(const char *name)
{
	return !strcmp(program_invocation_short_name, "tgtdock") && !access(name, F_OK);
}

int ioctl(int fd, unsigned long request, ...)
{
	va_list args;
	va_start(args, request);
	unsigned long arg = va_arg(args, unsigned long);
	va_end(args);
	if (request != FICLONE || !armed("/tmp/mock-clone"))
		return syscall(SYS_ioctl, fd, request, arg);
	struct stat st;
	if (fstat(arg, &st) || ftruncate(fd, st.st_size))
		return -1;
	char buf[4096];
	for (off_t pos = 0; pos < st.st_size; pos += sizeof(buf)) {
		pos = lseek(arg, pos, SEEK_DATA);
		if (pos < 0)
			return errno == ENXIO ? 0 : -1;
		if (pread(arg, buf, sizeof(buf), pos) != sizeof(buf) ||
		    pwrite(fd, buf, sizeof(buf), pos) != sizeof(buf))
			return -1;
	}
	return 0;
}

int linkat(int oldfd, const char *old, int newfd, const char *name, int flags)
{
	int rc = syscall(SYS_linkat, oldfd, old, newfd, name, flags);
	if (!rc && !strncmp(name, ".snapshot-", 10) && armed("/tmp/exit-link"))
		_exit(74);
	return rc;
}

int renameat2(int oldfd, const char *old, int newfd, const char *name, unsigned flags)
{
	int rc = syscall(SYS_renameat2, oldfd, old, newfd, name, flags);
	if (!rc && flags == RENAME_EXCHANGE && armed("/tmp/exit-exchange"))
		_exit(74);
	return rc;
}

int unlinkat(int fd, const char *path, int flags)
{
	int rc = fault() ? -1 : syscall(SYS_unlinkat, fd, path, flags);
	if (!rc && !strncmp(path, ".snapshot-", 10) && armed("/tmp/exit-unlink"))
		_exit(74);
	return rc;
}
