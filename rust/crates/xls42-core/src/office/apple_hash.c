// Allocate the opaque hash context using the target Apple SDK's definition.
#include <CommonCrypto/CommonDigest.h>
#include <stdlib.h>

CC_SHA256_CTX *off42_apple_sha256_new(void) {
    CC_SHA256_CTX *ctx = malloc(sizeof(*ctx));
    if (ctx && CC_SHA256_Init(ctx) != 1) {
        free(ctx);
        return NULL;
    }
    return ctx;
}

int off42_apple_sha256_update(CC_SHA256_CTX *ctx, const void *data, CC_LONG length) {
    return CC_SHA256_Update(ctx, data, length);
}

int off42_apple_sha256_final(CC_SHA256_CTX *ctx, unsigned char *out) {
    return CC_SHA256_Final(out, ctx);
}

void off42_apple_sha256_free(CC_SHA256_CTX *ctx) {
    free(ctx);
}
