#include <stdint.h>
#include <stdbool.h>
#include <stddef.h>

typedef uintptr_t (*DiskVisitor)(void *, uintptr_t, const uint8_t *, size_t, bool, uint64_t, uint64_t, bool);
bool dc_scan(const char *, void *, DiskVisitor);

typedef void (*ProcessVisitor)(void *, int, int, const char *, uint64_t, uint64_t, uint64_t, uint64_t);
void dc_processes(void *, ProcessVisitor);
