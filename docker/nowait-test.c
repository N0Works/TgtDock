/* SPDX-License-Identifier: GPL-2.0-only */
/* Compile against the patched TGT sources. Skip registration in this unit test. */
#define constructor unused
#include "bs_rdwr.c"
#include <assert.h>

static int attempts, queued, outcome;

ssize_t __wrap_preadv64v2(int fd, const struct iovec *iov, int count, off_t offset, int flags)
{
	assert(fd == 37 && count == 1 && offset == 4096 && flags == RWF_NOWAIT);
	assert(iov->iov_len == 4096);
	attempts++;
	if (outcome < 0) {
		errno = -outcome;
		return -1;
	}
	memset(iov->iov_base, 0x5a, outcome);
	return outcome;
}

int bs_thread_cmd_submit(struct scsi_cmd *cmd)
{
	assert(cmd->result == -1);
	queued++;
	return 7;
}

int main(void)
{
	struct scsi_lu lu = {0};
	struct td_piece part = {.fd = 37, .end = 8192};
	struct bs_rdwr_info *r;
	uint8_t cdb[16] = {READ_10}, data[4096];
	struct scsi_cmd cmd = {.dev = &lu, .scb = cdb, .tl = 4096, .offset = 4096};
	int fallback[] = {-EAGAIN, -EOPNOTSUPP, -ENOSYS, -EIO, 0, 2048};

	assert(rdwr_bst.bs_cmd_submit == td_rdwr_submit);
	assert(mmc_bst.bs_cmd_submit == bs_thread_cmd_submit);
	assert(smc_bst.bs_cmd_submit == bs_thread_cmd_submit);
	lu.bs_data = calloc(1, sizeof(*lu.bs_data) + sizeof(*r));
	assert(lu.bs_data);
	r = bs_rdwr_priv(&lu);
	r->size = part.end;
	r->parts = &part;
	scsi_set_in_buffer(&cmd, data);
	scsi_set_in_edtl(&cmd, sizeof(data));
	outcome = 4096;
	assert(td_rdwr_submit(&cmd) == 0 && attempts == 1 && !queued);
	assert(cmd.result == SAM_STAT_GOOD && data[4095] == 0x5a);
	cdb[0] = READ_16;
	cmd.result = -1;
	assert(td_rdwr_submit(&cmd) == 0 && attempts == 2 && !queued);
	cmd.result = -1;
	for (unsigned i = 0; i < ARRAY_SIZE(fallback); i++) {
		outcome = fallback[i];
		assert(td_rdwr_submit(&cmd) == 7 && (unsigned)queued == i + 1);
		assert(cmd.offset == 4096 && cmd.tl == 4096 && scsi_get_in_edtl(&cmd) == 4096);
	}
	assert(attempts == 2 + ARRAY_SIZE(fallback));
	attempts = 0;
	r->armed = 1;
	assert(td_rdwr_submit(&cmd) == 7);
	r->armed = 0;
	r->split = true;
	assert(td_rdwr_submit(&cmd) == 7);
	r->split = false;
	lu.bsoflags = O_DIRECT;
	assert(td_rdwr_submit(&cmd) == 7);
	lu.bsoflags = 0;
	cdb[0] = WRITE_10;
	assert(td_rdwr_submit(&cmd) == 7);
	cdb[0] = READ_10;
	cdb[1] = 0x10;
	assert(td_rdwr_submit(&cmd) == 7);
	cdb[1] = 0;
	cmd.offset = UINT64_MAX;
	assert(td_rdwr_submit(&cmd) == 7);
	cmd.offset = 0;
	scsi_set_in_edtl(&cmd, 8192);
	assert(td_rdwr_submit(&cmd) == 7);
	cmd.tl = 8192;
	assert(td_rdwr_submit(&cmd) == 7 && !attempts);
	free(lu.bs_data);
}
