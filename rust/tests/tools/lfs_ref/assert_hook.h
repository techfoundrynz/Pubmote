// Reports a failed littlefs assertion as an answer instead of ending the process.
void ref_assert_failed(void);
#define LFS_ASSERT(test) ((test) ? (void)0 : ref_assert_failed())
