/* SPDX-License-Identifier: GPL-2.0-only */
/* TgtDock contributors, 2026-12-25 UTC. Private datagram pair on tgtd's unused stdin. */
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/socket.h>
#include <unistd.h>

static inline void td_event(const char *kind, int tid, const char *key, const char *reason)
{
	static unsigned lost;
	char msg[112];
	int saved = errno, len;
	if (!getenv("TGTDOCK_EVENTS"))
		return;
	len = snprintf(msg, sizeof(msg), "%s %d %.32s %s", kind, tid, key, reason);
	if (len > 0 && (size_t)len < sizeof(msg) &&
	    send(STDIN_FILENO, msg, len, MSG_DONTWAIT | MSG_NOSIGNAL) < 0 &&
	    !__atomic_exchange_n(&lost, 1, __ATOMIC_RELAXED))
		eprintf("TgtDock event collection degraded; events may be missing\n");
	errno = saved;
}
