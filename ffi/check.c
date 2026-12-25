#include "flong.h"
#include <stdio.h>

int main(void) {
    static char request[1 << 16];
    size_t length = fread(request, 1, sizeof request, stdin);
    flong_outcome outcome = flong_run(length > 0 ? request : NULL, length);
    fwrite(outcome.text, 1, outcome.length, stdout);
    flong_free(outcome);
    return outcome.status;
}
