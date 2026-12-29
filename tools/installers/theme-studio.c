// "Theme Studio" in the Applications folder of a Mac. It is a part of Media Center, so this opens that app and
// asks for it. macOS finds the app by its identifier, wherever the owner keeps it.
#include <stdio.h>
#include <unistd.h>

int main(void) {
  execl("/usr/bin/open", "open", "-n", "-b", "io.github.baysidejr.media-center", "--args", "--", "--studio",
        (char *)NULL);
  perror("open");
  return 1;
}
