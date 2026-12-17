/* SPDX-License-Identifier: GPL-2.0-only */
/* Optional one-shot hint after a read gap (RFC 7143 section 11.19). */
#include <sys/timerfd.h>
#include "scsi.h"

static void pulse_close(struct iscsi_tcp_connection *tcp)
{
	tcp->pulse_pending = 0;
	if (tcp->pulse_fd >= 0) {
		tgt_event_del(tcp->pulse_fd);
		close(tcp->pulse_fd);
		tcp->pulse_fd = -1;
	}
}

static void pulse_expired(int fd, int events, void *data)
{
	struct iscsi_tcp_connection *tcp = data;
	struct iscsi_connection *conn = &tcp->iscsi_conn;
	uint64_t ticks;
	char byte;
	ssize_t n = read(fd, &ticks, sizeof(ticks));

	if (n < 0 && (errno == EINTR || errno == EAGAIN))
		return;
	if (n != sizeof(ticks)) {
		pulse_close(tcp);
		return;
	}
	if (!tcp->pulse_pending)
		return;
	tcp->pulse_pending = 0;
	if (conn->state != STATE_SCSI || conn->closed || !conn->session ||
	    conn->rx_task || conn->tx_task || !list_empty(&conn->tx_clist) ||
	    !list_empty(&conn->task_list) || tcp->nop_inflight_count ||
	    conn->rx_buffer != (void *)&conn->req.bhs || conn->rx_size != BHS_SIZE)
		return;
	/* The socket and timer can be ready in the same epoll batch. */
	if (recv(tcp->fd, &byte, 1, MSG_PEEK | MSG_DONTWAIT) < 0 && errno == EAGAIN)
		iscsi_queue_nop_in(tcp, ISCSI_RESERVED_TAG);
}

static void pulse_init(struct iscsi_tcp_connection *tcp)
{
	int fd;

	if (tcp->pulse_fd >= 0)
		return;
	fd = timerfd_create(CLOCK_MONOTONIC, TFD_NONBLOCK | TFD_CLOEXEC);
	if (fd < 0 || tgt_event_add(fd, EPOLLIN, pulse_expired, tcp)) {
		if (fd >= 0)
			close(fd);
		eprintf("Read pulse unavailable; continuing without it\n");
		return;
	}
	tcp->pulse_fd = fd;
}

/* Management and TCP callbacks run on the same TGT event loop. */
void iscsi_set_read_pulse(struct iscsi_target *target, int enabled)
{
	struct iscsi_tcp_connection *tcp;

	target->read_pulse = enabled;
	list_for_each_entry(tcp, &iscsi_tcp_conn_list, tcp_conn_siblings) {
		struct iscsi_connection *conn = &tcp->iscsi_conn;

		if (conn->closed || !conn->session || conn->session->target != target)
			continue;
		if (enabled)
			pulse_init(tcp);
		else
			pulse_close(tcp);
	}
}

static void pulse_after_read(struct iscsi_tcp_connection *tcp)
{
	struct iscsi_connection *conn = &tcp->iscsi_conn;
	const struct iscsi_cmd *cmd;
	const struct itimerspec once = { .it_value.tv_nsec = 4000000 };

	if (tcp->pulse_fd < 0 || conn->state != STATE_SCSI || !conn->tx_task ||
	    conn->rsp.bhs.opcode != ISCSI_OP_SCSI_DATA_IN || !conn->rsp.datasize ||
	    !(conn->rsp.bhs.flags & ISCSI_FLAG_DATA_STATUS) ||
	    !list_empty(&conn->tx_clist))
		return;
	cmd = (const struct iscsi_cmd *)&conn->tx_task->req;
	switch (cmd->cdb[0]) {
	case READ_6:
	case READ_10:
	case READ_12:
	case READ_16:
		/* Rearm, never accumulate a burst of timers or count a missed reply. */
		if (timerfd_settime(tcp->pulse_fd, 0, &once, NULL))
			pulse_close(tcp);
		else
			tcp->pulse_pending = 1;
	}
}
