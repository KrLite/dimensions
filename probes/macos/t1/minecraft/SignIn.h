#include <stdint.h>

// Transfers ownership of a read-only launch stream to the Java parent; -1 on failure.
int32_t t1_sign_in(void (*failed)(const char *));
int32_t t1_local_account(const char *directory);
