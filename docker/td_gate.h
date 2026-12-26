/* SPDX-License-Identifier: GPL-2.0-only */
/* Copyright (c) 2026 TgtDock contributors */
/* Included by bs_rdwr.c. The TGT event loop arms idle LUNs and admits logins;
 * only a backing-store worker may wait for the scanner to relinquish the job. */
#include <pthread.h>
#include <sys/file.h>

static int td_managed_lun(struct scsi_lu *lu)
{
	return lu->lun == 1 && lu->bs_data && lu->bst &&
		!strcmp(lu->bst->bs_name, "rdwr");
}

int td_split(struct scsi_lu *lu)
{
	return td_managed_lun(lu) && bs_rdwr_priv(lu)->split;
}

int td_fenced(struct scsi_lu *lu)
{
	return td_split(lu) && bs_rdwr_priv(lu)->fenced;
}

static int td_intact(struct bs_rdwr_info *rdwr)
{
	unsigned i;
	for (i = 0; i < rdwr->count; i++)
		if (!td_valid(&rdwr->parts[i]))
			return 0;
	return 1;
}

/* Prepare descriptors before SQLite commits. Only an explicit matching commit
 * exposes them to workers, without closing or replacing any live descriptor. */
tgtadm_err td_grow(struct scsi_lu *lu, const char *operation)
{
	struct bs_rdwr_info *r;
	const char *token;
	char path[64];
	unsigned i;

	if (!td_managed_lun(lu) || !(r = bs_rdwr_priv(lu))->split || !*operation)
		return TGTADM_INVALID_REQUEST;
	token = operation + 1;
	if (strspn(token, "0123456789abcdef") != 32 || strcmp(token + 32, ","))
		return TGTADM_INVALID_REQUEST;
	if (r->fenced && *operation != 'A')
		return TGTADM_LUN_ACTIVE;
	if (*operation == 'P') {
		td_discard(r, r->count);
		snprintf(path, sizeof(path), "/tmp/tgtdock/grow-%.32s", token);
		if (td_manifest(r, path)) {
			td_discard(r, r->count);
			return TGTADM_INVALID_REQUEST;
		}
		memcpy(r->stage, token, 32);
		return TGTADM_SUCCESS;
	}
	if (memcmp(r->stage, token, 32))
		return TGTADM_INVALID_REQUEST;
	if (*operation == 'A') {
		td_discard(r, r->count);
		return TGTADM_SUCCESS;
	}
	if (*operation != 'C' || r->loaded <= r->count)
		return TGTADM_INVALID_REQUEST;
	for (i = 0; i < r->loaded; i++)
		if (!td_valid(&r->parts[i]))
			return TGTADM_INVALID_REQUEST;
	/* Never stall the portal loop behind a boundary sync or a maintenance job. */
	if (pthread_mutex_trylock(&r->handoff))
		return TGTADM_LUN_ACTIVE;
	if (r->fenced) {
		pthread_mutex_unlock(&r->handoff);
		return TGTADM_LUN_ACTIVE;
	}
	if (!__atomic_load_n(&r->armed, __ATOMIC_ACQUIRE)) {
		for (i = r->count; i < r->loaded; i++) {
			struct td_piece *p = &r->parts[i];
			p->dirty = td_open(p->fd, p->path);
		}
	}
	r->count = r->loaded;
	r->size = r->parts[r->loaded - 1].end;
	lu->size = r->size;
	r->stage[0] = 0;
	pthread_mutex_unlock(&r->handoff);
	return TGTADM_SUCCESS;
}

tgtadm_err td_arm(struct scsi_lu *lu, const char *token)
{
	struct bs_rdwr_info *rdwr;
	struct stat gate;
	char name[80];
	int fd;

	if (!td_managed_lun(lu) || strspn(token, "0123456789abcdef") != 32 ||
	    strcmp(token + 32, ","))
		return TGTADM_INVALID_REQUEST;
	rdwr = bs_rdwr_priv(lu);
	if (rdwr->fenced || !td_intact(rdwr))
		return TGTADM_INVALID_REQUEST;
	snprintf(name, sizeof(name), "/tmp/tgtdock/gate-%.32s", token);
	fd = open(name, O_RDWR | O_NOFOLLOW | O_CLOEXEC | O_NONBLOCK);
	if (fd < 0)
		return TGTADM_INVALID_REQUEST;
	/* Each admission increments the acknowledgement count. Zero means a login won. */
	if (fstat(fd, &gate) || !S_ISREG(gate.st_mode) || gate.st_nlink != 1 ||
	    gate.st_uid != geteuid() || gate.st_size < 1 || gate.st_size > UINT32_MAX ||
	    !flock(fd, LOCK_SH | LOCK_NB) || errno != EWOULDBLOCK ||
	    ftruncate(fd, gate.st_size + 1)) {
		close(fd);
		return TGTADM_INVALID_REQUEST;
	}
	if (rdwr->gate >= 0)
		close(rdwr->gate);
	rdwr->gate = fd;
	td_tracking(rdwr, 0);
	__atomic_store_n(&rdwr->armed, 1, __ATOMIC_RELEASE);
	return TGTADM_SUCCESS;
}

/* Called only for a new, authenticated I_T nexus, never for discovery. */
int td_login(struct scsi_lu *lu)
{
	if (td_managed_lun(lu)) {
		struct bs_rdwr_info *rdwr = bs_rdwr_priv(lu);
		if (rdwr->split && (rdwr->fenced || !td_intact(rdwr)))
			return -1;
		/* Only the event loop replaces/closes gate, never an I/O thread. */
		if (__atomic_load_n(&rdwr->armed, __ATOMIC_ACQUIRE) && ftruncate(rdwr->gate, 0))
			return -1;
	}
	return 0;
}

static int td_resume(struct scsi_lu *lu)
{
	struct bs_rdwr_info *rdwr = bs_rdwr_priv(lu);
	int rc = 0;
	if (!__atomic_load_n(&rdwr->armed, __ATOMIC_ACQUIRE))
		return 0;
	pthread_mutex_lock(&rdwr->handoff);
	if (__atomic_load_n(&rdwr->armed, __ATOMIC_RELAXED)) {
		do {
			rc = flock(rdwr->gate, LOCK_SH);
		} while (rc && errno == EINTR);
		if (!rc) {
			/* Rebase tracking only after the final share and cache update. */
			td_tracking(rdwr, 1);
			__atomic_store_n(&rdwr->armed, 0, __ATOMIC_RELEASE);
		}
	}
	pthread_mutex_unlock(&rdwr->handoff);
	return rc;
}
