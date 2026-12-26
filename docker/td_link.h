/* SPDX-License-Identifier: GPL-2.0-only */
/* TgtDock contributors, 2026-12-26 UTC. Observe confirmed inbound traffic only. */
#include <time.h>
#include "../td_events.h"

static uint64_t td_millis(clockid_t clock)
{
	struct timespec t;
	if (clock_gettime(clock, &t))
		return 0;
	return (uint64_t)t.tv_sec * 1000 + t.tv_nsec / 1000000;
}

void td_contact(struct iscsi_connection *conn, enum td_input input)
{
	struct iscsi_target *target;
	if (!conn->session || conn->td_session != 1 || conn->closed)
		return;
	target = conn->session->target;
	if (input == TD_ESTABLISHED) {
		if (target->td_link == TD_LOST || target->td_link == TD_LOGOUT)
			td_event("reconnected", conn->tid, "-", "-");
		target->td_link = TD_CONNECTED;
		target->td_io = 0;
	}
	if (input == TD_PROBE_REPLY)
		target->td_link = TD_CONNECTED;
	if (input == TD_DATA)
		target->td_io = td_millis(CLOCK_MONOTONIC);
	target->td_contact = td_millis(CLOCK_REALTIME);
}

static void td_link_report(struct iscsi_target *target, struct concat_buf *b)
{
	const char *state = "waiting";
	uint64_t now = td_millis(CLOCK_MONOTONIC);
	switch (target->td_link) {
	case TD_WAITING: break;
	case TD_CONNECTED:
		state = target->td_io && now >= target->td_io && now - target->td_io < 10000 ?
			"active" : "idle";
		break;
	case TD_LATE: state = "unresponsive"; break;
	case TD_LOST: state = "lost"; break;
	case TD_LOGOUT: state = "logout"; break;
	}
	concat_printf(b, _TAB2 "Client link: %s %llu\n", state, (unsigned long long)target->td_contact);
}
