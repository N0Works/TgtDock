/* SPDX-License-Identifier: GPL-2.0-only */
/* Link only the storage I/O path from the pinned, patched TGT. */
#define constructor unused
#include "bs_rdwr.c"
#include <assert.h>

static int warnings;
void log_error(const char *fmt, ...)
{
	warnings++;
}

int main(void)
{
	int pair[2];
	char data[4096] = {0}, msg[112];
	struct td_piece p = {.fd = -1, .end = sizeof(data),
		.path = "/disks/.tgtdock/0123456789abcdef0123456789abcdef.raw"};
	struct bs_rdwr_info r = {.tid = 42, .parts = &p, .count = 1, .size = sizeof(data)};
	const char *names[] = {"read", "write", "reclaim", "flush"};
	assert(!socketpair(AF_UNIX, SOCK_DGRAM, 0, pair));
	assert(dup2(pair[0], STDIN_FILENO) == STDIN_FILENO);
	assert(!setenv("TGTDOCK_EVENTS", "1", 1));
	for (int op = TD_READ; op <= TD_SYNC; op++) {
		char expected[112];
		assert(td_io(&r, op, data, 0, sizeof(data)) == -1 && errno == EBADF);
		int n = snprintf(expected, sizeof(expected), "%s 42 0123456789abcdef0123456789abcdef io", names[op]);
		assert(recv(pair[1], msg, sizeof(msg), MSG_DONTWAIT) == n && !memcmp(expected, msg, n));
	}
	p.fd = open("/dev/null", O_RDONLY);
	assert(td_io(&r, TD_READ, data, 0, sizeof(data)) == -1 && errno == EIO);
	int n = recv(pair[1], msg, sizeof(msg), MSG_DONTWAIT);
	assert(n > 6 && !memcmp(msg + n - 6, " short", 6));
	while (send(pair[0], data, sizeof(data), MSG_DONTWAIT) > 0) {}
	assert(errno == EAGAIN);
	for (int i = 0; i < 100; i++)
		assert(td_io(&r, TD_WRITE, data, 0, sizeof(data)) == -1 && errno == EBADF);
	assert(warnings == 1);
	p.fd = open("/dev/zero", O_RDONLY);
	assert(td_io(&r, TD_READ, data, 0, sizeof(data)) == sizeof(data));
}
