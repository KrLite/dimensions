#include "flutter_window.h"

#include <flutter/method_channel.h>
#include <flutter/standard_method_codec.h>
#include <tlhelp32.h>

#include <cstdint>
#include <filesystem>
#include <optional>

#include "flutter/generated_plugin_registrant.h"

namespace {

constexpr bool IsGamePid(int64_t pid, uint32_t self) {
  return pid > 0 && pid <= UINT32_MAX && pid != self;
}

static_assert(IsGamePid(42, 7) && IsGamePid(0x80000000LL, 7));
static_assert(!IsGamePid(7, 7) && !IsGamePid(-1, 7) && !IsGamePid(0, 7));
static_assert(!IsGamePid(0x10000002aLL, 7));  // Must not truncate to PID 42.

bool IsDirectChild(DWORD pid, HANDLE process) {
  HANDLE snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
  if (snapshot == INVALID_HANDLE_VALUE) {
    return false;
  }
  PROCESSENTRY32W entry{};
  entry.dwSize = sizeof(entry);
  BOOL found = Process32FirstW(snapshot, &entry);
  while (found && entry.th32ProcessID != pid) {
    found = Process32NextW(snapshot, &entry);
  }
  CloseHandle(snapshot);
  if (!found || entry.th32ParentProcessID != GetCurrentProcessId()) {
    return false;
  }

  // A process can outlive its parent and retain a since-reused parent PID.
  FILETIME parent_start, child_start, exit, kernel, user;
  return GetProcessTimes(GetCurrentProcess(), &parent_start, &exit, &kernel,
                         &user) &&
         GetProcessTimes(process, &child_start, &exit, &kernel, &user) &&
         CompareFileTime(&parent_start, &child_start) <= 0;
}

struct WindowSearch {
  DWORD pid;
  HWND window;
};

BOOL CALLBACK FindGameWindow(HWND window, LPARAM data) {
  auto& search = *reinterpret_cast<WindowSearch*>(data);
  DWORD owner = 0;
  GetWindowThreadProcessId(window, &owner);
  if (owner != search.pid || !IsWindowVisible(window) ||
      GetWindow(window, GW_OWNER) != nullptr) {
    return TRUE;
  }
  search.window = window;
  return FALSE;
}

bool SameLaunch(HANDLE process, int64_t started) {
  FILETIME creation, exit, kernel, user;
  if (started <= 0 || !GetProcessTimes(process, &creation, &exit, &kernel, &user)) {
    return false;
  }
  const uint64_t stamp = (static_cast<uint64_t>(creation.dwHighDateTime) << 32) |
                         creation.dwLowDateTime;
  return static_cast<uint64_t>(started) == stamp;
}

bool RequestGameWindow(int64_t pid, bool close, int64_t started) {
  if (!IsGamePid(pid, GetCurrentProcessId())) {
    return false;
  }
  WindowSearch search{static_cast<DWORD>(pid), nullptr};
  HANDLE process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE,
                               FALSE, search.pid);
  if (!process) {
    return false;
  }
  bool success = false;
  if (started ? SameLaunch(process, started) : IsDirectChild(search.pid, process)) {
    EnumWindows(FindGameWindow, reinterpret_cast<LPARAM>(&search));
    if (search.window && WaitForSingleObject(process, 0) == WAIT_TIMEOUT) {
      if (close) {
        success = PostMessageW(search.window, WM_CLOSE, 0, 0) != FALSE;
      } else {
        if (IsIconic(search.window)) {
          ShowWindowAsync(search.window, SW_RESTORE);
        }
        success = SetForegroundWindow(search.window) != FALSE;
      }
    }
  }
  CloseHandle(process);
  return success;
}

void RegisterGameWindowChannel(flutter::FlutterEngine* engine) {
  flutter::MethodChannel<flutter::EncodableValue> channel(
      engine->messenger(), "dev.krlite.dimensions/game-window",
      &flutter::StandardMethodCodec::GetInstance());
  channel.SetMethodCallHandler([](const auto& call, auto result) {
    const bool close = call.method_name() == "close";
    if (!close && call.method_name() != "focus") {
      result->NotImplemented();
      return;
    }
    const auto* args = call.arguments();
    const auto integer = [](const flutter::EncodableValue* value) -> int64_t {
      if (const auto* small = std::get_if<int32_t>(value)) return *small;
      if (const auto* large = std::get_if<int64_t>(value)) return *large;
      return 0;
    };
    const auto* record = std::get_if<flutter::EncodableList>(args);
    if (record && (record->size() != 2 || integer(&record->at(1)) <= 0)) {
      result->Success(flutter::EncodableValue(false));
      return;
    }
    const auto pid = integer(record ? &record->at(0) : args);
    const auto started = record ? integer(&record->at(1)) : 0;
    result->Success(flutter::EncodableValue(RequestGameWindow(pid, close, started)));
  });
}

}  // namespace

FlutterWindow::FlutterWindow(const flutter::DartProject& project)
    : project_(project) {}

FlutterWindow::~FlutterWindow() {
  if (large_icon_) DestroyIcon(large_icon_);
  if (small_icon_) DestroyIcon(small_icon_);
}

bool FlutterWindow::SetAppIcon(const std::string& path) {
  const auto file = std::filesystem::u8path(path);
  auto load = [&](int metric) {
    const int size = GetSystemMetrics(metric);
    return static_cast<HICON>(LoadImageW(nullptr, file.c_str(), IMAGE_ICON,
                                         size, size, LR_LOADFROMFILE));
  };
  HICON large = load(SM_CXICON);
  HICON small = load(SM_CXSMICON);
  if (!large || !small) {
    if (large) DestroyIcon(large);
    if (small) DestroyIcon(small);
    return false;
  }
  SendMessage(GetHandle(), WM_SETICON, ICON_BIG, reinterpret_cast<LPARAM>(large));
  SendMessage(GetHandle(), WM_SETICON, ICON_SMALL, reinterpret_cast<LPARAM>(small));
  // Only the file-loaded handles belong to us, not the original class icon.
  if (large_icon_) DestroyIcon(large_icon_);
  if (small_icon_) DestroyIcon(small_icon_);
  large_icon_ = large;
  small_icon_ = small;
  return true;
}

bool FlutterWindow::OnCreate() {
  if (!Win32Window::OnCreate()) {
    return false;
  }

  RECT frame = GetClientArea();

  // The size here must match the window dimensions to avoid unnecessary surface
  // creation / destruction in the startup path.
  flutter_controller_ = std::make_unique<flutter::FlutterViewController>(
      frame.right - frame.left, frame.bottom - frame.top, project_);
  // Ensure that basic setup of the controller was successful.
  if (!flutter_controller_->engine() || !flutter_controller_->view()) {
    return false;
  }
  RegisterPlugins(flutter_controller_->engine());
  RegisterGameWindowChannel(flutter_controller_->engine());
  flutter::MethodChannel<flutter::EncodableValue> icons(
      flutter_controller_->engine()->messenger(), "dev.krlite.dimensions/icon",
      &flutter::StandardMethodCodec::GetInstance());
  icons.SetMethodCallHandler([this](const auto& call, auto result) {
    const auto* path = std::get_if<std::string>(call.arguments());
    if (call.method_name() != "set" || !path) {
      result->NotImplemented();
      return;
    }
    result->Success(flutter::EncodableValue(SetAppIcon(*path)));
  });
  SetChildContent(flutter_controller_->view()->GetNativeWindow());

  flutter_controller_->engine()->SetNextFrameCallback([&]() {
    this->Show();
  });

  // Flutter can complete the first frame before the "show window" callback is
  // registered. The following call ensures a frame is pending to ensure the
  // window is shown. It is a no-op if the first frame hasn't completed yet.
  flutter_controller_->ForceRedraw();

  return true;
}

void FlutterWindow::OnDestroy() {
  if (flutter_controller_) {
    flutter_controller_ = nullptr;
  }

  Win32Window::OnDestroy();
}

LRESULT
FlutterWindow::MessageHandler(HWND hwnd, UINT const message,
                              WPARAM const wparam,
                              LPARAM const lparam) noexcept {
  // Give Flutter, including plugins, an opportunity to handle window messages.
  if (flutter_controller_) {
    std::optional<LRESULT> result =
        flutter_controller_->HandleTopLevelWindowProc(hwnd, message, wparam,
                                                      lparam);
    if (result) {
      return *result;
    }
  }

  switch (message) {
    case WM_FONTCHANGE:
      flutter_controller_->engine()->ReloadSystemFonts();
      break;
  }

  return Win32Window::MessageHandler(hwnd, message, wparam, lparam);
}
