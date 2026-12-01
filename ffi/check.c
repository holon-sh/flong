#include "flong.h"
#include <stdio.h>
#include <stdlib.h>

int main(void) {
    char *request = NULL;
    size_t length = 0, read;
    do {
        request = realloc(request, length + 65536);
        read = fread(request + length, 1, 65536, stdin);
        length += read;
    } while (read > 0);
    flong_outcome outcome = flong_run(length > 0 ? request : NULL, length);
    fwrite(outcome.text, 1, outcome.length, stdout);
    flong_free(outcome);
    free(request);
    return outcome.status;
}
