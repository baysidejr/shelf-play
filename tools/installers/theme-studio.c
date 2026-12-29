// "Theme Studio" in the Applications folder of a Mac. It is a part of Media Center, so this opens that app and
// asks for it.
#include <libgen.h>
#include <limits.h>
#include <mach-o/dyld.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/wait.h>
#include <unistd.h>

// Whether macOS opened Theme Studio. `how` is an option of `open`, or NULL when `app` is a path.
static int opens(const char *how, const char *app) {
  pid_t child = fork();
  if (child == 0) {
    if (how)
      execl("/usr/bin/open", "open", "-n", how, app, "--args", "--", "--studio", (char *)NULL);
    else
      execl("/usr/bin/open", "open", "-n", app, "--args", "--", "--studio", (char *)NULL);
    _exit(1);
  }
  int status = 1;
  return child > 0 && waitpid(child, &status, 0) == child && status == 0;
}

int main(void) {
  // Next to this app, as in the disk image. Not from the image itself: macOS then runs a copy elsewhere.
  char path[PATH_MAX], folder[PATH_MAX], app[PATH_MAX + 32];
  uint32_t size = sizeof path;
  if (_NSGetExecutablePath(path, &size) == 0 && realpath(path, folder)) {
    char *up = folder;
    for (int level = 0; level < 4; level++)
      up = dirname(up);
    snprintf(app, sizeof app, "%s/Media Center.app", up);
    if (access(app, F_OK) == 0 && opens(NULL, app))
      return 0;
  }
  // Wherever else the owner keeps it.
  if (opens("-b", "io.github.baysidejr.media-center"))
    return 0;
  execl("/usr/bin/osascript", "osascript", "-e",
        "display alert \"Theme Studio needs Media Center\" message "
        "\"Drag Media Center to the Applications folder too, and open Theme Studio again.\"",
        (char *)NULL);
  return 1;
}
