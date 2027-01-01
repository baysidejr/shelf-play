// A small game for Windows, for check.sh: it fills the screen for a while, and writes down how it was started.
#include <stdio.h>
#include <windows.h>

int main(int count, char **arguments) {
    WNDCLASSA kind = {0};
    kind.lpfnWndProc = DefWindowProcA;
    kind.lpszClassName = "TestGame";
    kind.hbrBackground = CreateSolidBrush(RGB(200, 40, 90));
    RegisterClassA(&kind);
    int width = GetSystemMetrics(SM_CXSCREEN), height = GetSystemMetrics(SM_CYSCREEN);
    HWND window = CreateWindowExA(0, "TestGame", "Test game", WS_POPUP | WS_VISIBLE, 0, 0, width, height,
                                  NULL, NULL, NULL, NULL);
    FILE *note = fopen("started.txt", "w");
    if (!window || !note) return 1;
    for (int i = 1; i < count; i++) fprintf(note, "%s\n", arguments[i]);
    fclose(note);
    for (ULONGLONG end = GetTickCount64() + 40000; GetTickCount64() < end; Sleep(20)) {
        MSG message;
        while (PeekMessageA(&message, NULL, 0, 0, PM_REMOVE)) DispatchMessageA(&message);
    }
    return 0;
}
