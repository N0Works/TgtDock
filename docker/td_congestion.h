/* SPDX-License-Identifier: GPL-2.0-only */
/* TgtDock, 2026-12-17 UTC: change only the selected target's TCP sockets. */
static int set_congestion(struct iscsi_tcp_connection *tcp, const char *mode)
{
	char current[32] = {0};
	socklen_t len = sizeof(current);

	/* Remember the socket's actual initial algorithm, including route overrides. */
	if (!mode && !tcp->original_cc[0])
		return 0;
	if (getsockopt(tcp->fd, SOL_TCP, TCP_CONGESTION, current, &len))
		return -1;
	if (!tcp->original_cc[0])
		memcpy(tcp->original_cc, current, sizeof(current));
	if (!mode)
		mode = tcp->original_cc;
	if (!strcmp(current, mode))
		return 0;
	return setsockopt(tcp->fd, SOL_TCP, TCP_CONGESTION, mode, strlen(mode));
}

int iscsi_set_congestion(struct iscsi_target *target, const char *value)
{
	struct iscsi_tcp_connection *tcp;
	const char *mode;

	if (!strcmp(value, "host"))
		mode = NULL;
	else if (!strcmp(value, "reno"))
		mode = "reno";
	else if (!strcmp(value, "bbr"))
		mode = "bbr";
	else
		return -1;

	list_for_each_entry(tcp, &iscsi_tcp_conn_list, tcp_conn_siblings) {
		struct iscsi_connection *conn = &tcp->iscsi_conn;

		if (conn->closed || !conn->session || conn->session->target != target)
			continue;
		if (set_congestion(tcp, mode))
			return -1;
	}
	target->tcp_cc = mode;
	return 0;
}
