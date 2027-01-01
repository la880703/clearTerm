# ClearTerm 기획 및 설계 문서 (Specification)

## 1. 제품 개요

**ClearTerm**은 Windows 환경에서 **PuTTY 수준의 초고속 반응성**, **완전한 스크린 리더 접근성**, 그리고 **정확한 VT100/VT220/xterm 터미널 에뮬레이션**을 제공하는 경량 네이티브 Win32 터미널 에뮬레이터입니다.

### 1.1 기획 배경 및 해결 목표
기존 Windows 터미널 도구들이 가진 구조적 한계를 근본적으로 해소하는 것을 목표로 합니다.

- **Windows Terminal의 대량 출력 멈춤(Freeze) 해결**: 대량 로그 출력 시 UI 및 스크린 리더가 장시간 멈추는 문제를 원천 차단합니다.
- **MinTTY의 화면·접근성 어긋남 해결**: 0번 행(맨 윗줄) 누락, 커서·한글 전각 문자 위치 불일치 문제를 해결합니다.
- **Windows 네이티브 SSH + Vim/tmux 호환성 확보**: Cygwin 등 별도 계층 없이 Windows 기본 셸(`powershell.exe`, `cmd.exe`, `pwsh.exe`)과 Windows 내장 `ssh.exe`만으로 `Ctrl+Space`, `tmux` copy-mode 방향키, OSC 창 제목 등이 완벽히 동작하도록 합니다.
- **불필요한 음성 간섭 없는 접근성**: 강제 음성 푸시 없이 스크린 리더(NVDA, JAWS, 내레이터, 센스리더)의 자체 읽기 설정과 키보드·마우스·리뷰 커서 탐색에 정확히 응답합니다.

### 1.2 범위 및 비목표 (Non-Goals)
- **포함 범위**: 로컬 셸 및 CLI 프로그램(`powershell.exe`, `pwsh.exe`, `cmd.exe`, `wsl.exe`, `ssh.exe` 등)을 호스팅하는 멀티 탭 터미널 에뮬레이터.
- **비목표**: PuTTY와 같은 자체 내장 SSH/Telnet/Serial 프로토콜 클라이언트 기능은 구현하지 않습니다. 원격 접속은 OS 내장 `ssh.exe` 등 외부 CLI 클라이언트에 위임합니다.

---

## 2. 핵심 시스템 아키텍처

ClearTerm은 Rust + 순수 Win32 API(GDI + ConPTY + UI Automation)로 구성된 단일 네이티브 실행 파일(`clearterm.exe`)입니다.

### 2.1 스레드 및 스냅샷 구조
- **PTY 읽기 / VT 파싱 전용 스레드 (`src/pty.rs`)**:
  - Windows ConPTY(`CreatePseudoConsole`, `STARTF_USESTDHANDLES`) 출력을 별도 스레드에서 읽고 VT 상태 머신으로 처리합니다.
  - `PeekNamedPipe` 기반 동적 배칭으로 대화형 키 입력에는 `<1ms` 즉시 반응하고, 대량 출력 폭주 시에는 프레임 갱신 알림을 최대 60fps로 제한하여 UI 입력(`Ctrl+C`, 탭 전환)이 지연되지 않습니다.
- **프로세스 트리 정리 및 종료 감시 (`src/pty.rs`)**:
  - 각 ConPTY 세션에 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` Win32 Job Object를 연결하여 탭이나 앱 종료 시 하위 손자 프로세스까지 고아 프로세스 없이 일괄 정리합니다.
  - ConPTY 특성상 셸 종료 후에도 `conhost.exe`가 출력 파이프를 열어 두는 문제를 해결하기 위해, 복제된 프로세스 핸들에 `WaitForSingleObject`와 `GetExitCodeProcess`를 대기하는 전용 감시 스레드를 둡니다.
  - 셸 종료 시 잔여 출력을 플러시(60ms)한 뒤 `ClosePseudoConsole`를 호출하고 `WM_APP_PTY_EXIT` 메시지로 종료 코드와 함께 UI에 즉시 통지합니다(명시적 `shutdown()` 이후에는 중복 통지 차단).
- **불변 뷰포트 스냅샷 (`Arc<ViewportSnapshot>`, `src/terminal/snapshot.rs`)**:
  - UI 렌더링과 UIA 쿼리는 PTY 락을 잡지 않고 불변 `Arc<ViewportSnapshot>`만 원자적으로 참조합니다.
  - 단일 스냅샷이 화면 셀, UTF-16 문서 버퍼, `col_to_utf16` / `utf16_to_cell` 양방향 인덱스, `caret_utf16`, 창 제목, 터미널 모드를 모두 포함하여 렌더링·캐럿·UIA 간 불일치를 구조적으로 차단합니다.

### 2.2 창 계층 및 GDI 직접 렌더링 (`src/app.rs`, `src/renderer.rs`)
- **독립 자식 창 분리**:
  - 메인 프레임(`ClearTermMainWindow`, `WS_EX_APPWINDOW`) 아래에 탭 표시줄(`WC_TABCONTROLW`)과 터미널 뷰포트(`ClearTermViewport`)를 독립된 형제 자식 창으로 배치합니다.
  - 뷰포트의 클라이언트 좌표 `y = 0`이 항상 터미널 0번 행(맨 윗줄)과 1:1 일치하여 맨 윗줄 클리핑이나 오프셋 어긋남이 발생하지 않습니다.
- **깜빡임 없는 PuTTY 방식 직접 페인팅**:
  - `WM_ERASEBKGND`를 소비(`1` 반환)하고 `ScrollWindowEx`를 사용하지 않습니다.
  - 모든 행을 `ExtTextOutW(ETO_OPAQUE | ETO_CLIPPED)`와 재사용 `lpDx` 간격 배열로 직접 그려, 한글/CJK 전각 문자가 섞인 줄도 픽셀 단위로 정확하게 정렬됩니다.
  - 밑줄·취소선·여백·커서 오버레이 역시 `ExtTextOutW(ETO_OPAQUE)` 무핸들 채우기로 처리해 프레임당 GDI 브러시 생성/파괴 및 힙 할당을 제거합니다.

### 2.3 UI 스레드 재진입 안전성 및 오류 복구 (`src/main.rs`, `src/app.rs`)
- `WndProc`의 모든 상태 접근은 `RefCell::try_borrow` / `try_borrow_mut`를 사용하고, 포커스 이동(`WM_APP_FOCUS_VIEWPORT`), 창 닫기(`WM_CLOSE`), 모달 다이얼로그(`WM_APP_OPEN_SETTINGS`, `WM_APP_SHOW_ABOUT`) 및 UIA 이벤트 발송은 상태 차용 밖에서 비동기(`PostMessageW`) 또는 스코프 해제 후 수행합니다.
- GUI 서브시스템(`windows_subsystem = "windows"`) 실행 중 예기치 않은 오류가 발생해도 무음 종료되지 않도록 전역 패닉 훅과 시작 오류 핸들러가 `%TEMP%\clearterm_crash.log` 기록 및 `MessageBoxW` 안내를 수행합니다.

---

## 3. 터미널 에뮬레이션 및 키 입력 규격

### 3.1 VT/ANSI 에뮬레이션 (`src/terminal/`)
- Alacritty의 `vte` 상태 머신(Paul Williams VT500 규격) 기반 파서.
- **색상**: 16색, xterm 256색, 24-bit TrueColor(RGB), 굵게/기울임/밑줄/반전/흐림 속성. 기본 `ClassicDark` 테마는 `0m` 일반 전경(선명한 고대비 원색), `1m` Bold/밝은 색(밝은 파스텔 톤), `40m`–`47m` 배경(짙은 원색 유지)을 분리 적용해 가독성과 구분도를 높였습니다.
- **화면 제어**: 대체 화면 버퍼(`?1049`), 스크롤 영역(`DECSTBM`), 보류 줄바꿈(`DECAWM/xenl`), 삽입/삭제(`ICH`/`DCH`/`IL`/`DL`), DEC 특수 그래픽 박스 문자, Synchronized Output(`?2026`), Bracketed Paste(`?2004`), SGR(`?1006`)/X10 마우스 프로토콜, 포커스 이벤트(`?1004`).
- **유니코드 및 한글**: `unicode-width` 기반 전각(2셀) 문자 처리, 결합 문자, Windows 한글 IME 조합창 위치의 실시간 커서 추적(`ImmSetCompositionWindow`).
- **기본 터미널 환경 변수**: 프로세스 시작 시 `TERM`과 `COLORTERM`이 미설정된 경우 각각 `xterm-256color`, `truecolor`를 기본 설정하여 Windows `ssh.exe` 및 원격 셸(`.bashrc`, `.zshrc`)이 256색·TrueColor·OSC 창 제목 신호를 자동 활성화하도록 합니다.

### 3.2 창 제목 신호 (OSC & Title Stack)
- `OSC 0`(아이콘+창 제목), `OSC 2`(창 제목), `OSC 30`(탭/창 제목)을 지원합니다.
- 파라미터에 세미콜론(`;`)이 포함되어도 잘리지 않도록 `&params[1..]`을 `";"`로 복원하며, `BEL`(`\x07`)과 `ST`(`ESC \`) 종결자를 모두 처리합니다.
- 제어 문자를 정제하고, 빈 제목 수신 시 셸 기본 제목으로 복원합니다.
- `OSC 1`(아이콘 이름)은 `OSC 2`로 지정된 창 제목을 덮어쓰지 않고 보조 제목(fallback)으로만 동작합니다.
- `CSI 22;0|2t` / `CSI 23;0|2t` 제목 스택(push/pop, 최대 32단계)을 지원해 Vim·tmux 등 전체 화면 앱 종료 시 이전 셸 제목으로 자동 복원됩니다.

### 3.3 키보드 입력 인코딩 (`src/input.rs`, `src/app.rs`)
- `DECCKM(?1)` 애플리케이션 커서 키, 수정자 조합(`Shift`/`Alt`/`Ctrl`), `F1`–`F12`, `Shift+Tab`(`ESC [ Z`), `Alt+영문자/숫자/기호`(Meta `ESC <문자>` — `Alt+[`, `Alt+]`, `Alt+{`, `Alt+}`, `Alt+.`, `Alt+<`, `Alt+>`, `Alt+/`, `Alt+Shift+0..9` 등)를 xterm/PuTTY 규격대로 전송합니다.
- **제어 문자 조합의 PuTTY/xterm 호환성**:
  - `Ctrl+Space`, `Ctrl+@`, `Ctrl+2` → 단일 `0x00`(NUL) 전송
  - `Ctrl+[` → `0x1b`, `Ctrl+\` → `0x1c`, `Ctrl+]` → `0x1d`
  - `Ctrl+^` / `Ctrl+6` → `0x1e`
  - `Ctrl+_` (`Ctrl+Shift+-`) / `Ctrl+/` → `0x1f` (글꼴 축소 단축키는 `Ctrl+-`에만 한정해 `Ctrl+_`와 충돌 방지)
- **`WM_CHAR` 누수 차단**: `WM_KEYDOWN`에서 처리된 키에 대해 `TranslateMessage`가 후속 생성하는 `WM_CHAR`/`WM_SYSCHAR`를 `suppress_next_char` 플래그와 순수 Ctrl 키 필터(AltGr `Ctrl+Alt` 보존)로 정확히 차단합니다. 이를 통해 Windows `ssh.exe` 위 Vim에서 `Ctrl+Space` 입력 시 공백(`0x20`)이 뒤따라 전송되는 문제를 방지합니다.
- **클립보드 및 붙여넣기 보안**: Bracketed Paste(`?2004`) 활성 시 클립보드 텍스트 내부에 포함된 `ESC[200~` / `ESC[201~` 시퀀스를 제거해 붙여넣기 탈출 명령 주입을 차단하며, Win32 클립보드 읽기 시 `GlobalSize` 경계 검사를 수행합니다. `OSC 52`(원격 클립보드 접근)와 `CSI 21t`(창 제목 에코)는 보안상 의도적으로 미구현합니다.

---

## 4. 스크린 리더 접근성 설계

ClearTerm의 접근성 설계는 다음 불변 원칙을 최우선으로 합니다.

### 4.1 강제 음성 푸시 금지 (스크린 리더 자율 제어 존중)
- `UiaRaiseNotificationEvent`나 `UIA_LiveSettingPropertyId` 같은 강제 음성 푸시 메커니즘을 **일절 사용하지 않습니다**.
- 실시간 동적 출력 자동 읽기 여부는 스크린 리더 자체 설정(예: NVDA `NVDA+5`)에 온전히 위임합니다.

### 4.2 O(viewport) Bounded UIA & Burst Controller (`src/uia.rs`, `src/tab.rs`)
- `ClearTermViewport`에 스레드 안전한 서버 측 UIA 프로바이더(`ProviderOptions_ServerSideProvider`)로 `IRawElementProviderSimple`, `ITextProvider`, `ITextProvider2`, `ITextRangeProvider`를 구현합니다.
- UIA `DocumentRange`는 항상 **현재 보이는 뷰포트 크기(`O(viewport)`)**로 제한하여 수십만 줄의 스크롤백이 쌓여도 UIA 응답 시간이 일정하게 유지됩니다.
- `BurstController`가 250ms 내 `16KB` 초과 또는 `18줄` 초과 스크롤을 감지하면 폭주 구간 동안 `TextChanged` 이벤트 폭주를 억제하고, 출력이 `180ms` 이상 안정화된 시점에 1회 깔끔하게 동기화합니다. 사용자 키 입력 시 폭주 상태를 즉시 해제합니다.

### 4.3 키보드·마우스·리뷰 커서 탐색 및 포커스 복귀 안정성
- **키보드 및 캐럿 추적**: Win32 네이티브 캐럿(`SetCaretPos`)과 `ITextProvider2::GetCaretRange`를 단일 스냅샷의 `caret_utf16`으로 동기화합니다.
- **마우스 탐색**: `RangeFromPoint`와 `GetBoundingRectangles`가 전각 문자 폭을 포함한 정확한 화면 좌표를 반환합니다.
- **NVDA 랩탑 모드(`NVDA+L`) 및 행 탐색**: `ITextRangeProvider::Move(TextUnit_Line, ±1)`가 축퇴 범위(degenerate range)와 확장 범위 모두에서 줄 중간에 걸리거나 마지막 줄에서 루프하지 않고 정확히 인접 행으로 이동하며 0번 행을 보존합니다.
- **Enter 후 셸 프롬프트 중복·강제 낭독 방지**:
  - 일반 UIA `Document` 컨트롤에서 NVDA `EditableTextBase.script_caret_newLine`이 `Enter` 직후 캐럿 이동 여부와 무관하게 `GetCaretRange()`/`GetSelection()`의 현재 줄(`PS ...>`, `%`, `$`, `user@host$`)을 읽어 버리는 문제를 해결하기 위해, `VK_RETURN` 입력 직후 `160ms` 동안 `GetCaretRange()` 및 접힌 `GetSelection()`에서 생성된 범위의 줄 확장(`ExpandToEnclosingUnit(Line)`)과 `GetText`를 빈 새 줄처럼 처리합니다.
  - `DocumentRange()`, `RangeFromPoint()`(마우스 탐색), 명시적 리뷰 커서 `Move()`, 방향키·문자 입력·마우스 클릭 직후에는 즉시 정상 텍스트를 반환하여 탐색 지연은 0ms로 유지합니다.
  - `TextSelectionChanged` 이벤트는 최근 비-Enter 키 입력(`350ms` 이내)이 있을 때만 발생시켜 비동기 프롬프트 출력 시 불필요한 캐럿 낭독을 차단합니다.
- **포커스 상실 후 복귀 보장**:
  - 스레드 종속적인 Win32 `GetFocus()` 대신 `WM_SETFOCUS`/`WM_KILLFOCUS`에서 갱신되는 스레드 안전 `has_focus: AtomicBool`을 `GetCaretRange(isActive)` 및 `UIA_HasKeyboardFocusPropertyId`에 제공합니다.
  - `UIA_IsEnabledPropertyId`, `UIA_NativeWindowHandlePropertyId`를 명시 노출합니다.
  - 메인 창 `WM_ACTIVATE`(활성화 시)가 즉시 `ClearTermViewport`로 포커스를 전달하고, `WM_SETFOCUS`에서 `UIA_AutomationFocusChangedEventId` 및 `UIA_Text_TextSelectionChangedEventId`를 발생시켜 Alt+Tab이나 다른 창 전환 후 복귀해도 모든 탐색 키가 끊김 없이 동작합니다.

### 4.4 UIA 이름 동기화 및 불필요한 제목 낭독 방지
- `UiaSharedState::update_snapshot`(텍스트/선택 갱신)과 `UiaSharedState::set_name`(이름 속성 갱신)을 완전히 분리하고, 단일 포맷(`"탭 N - 제목"` / `"Tab N - Title"`)으로 일관되게 유지합니다.
- PTY 입출력이나 OSC 제목 갱신 중에는 창 제목·탭 제목·UIA 이름 속성 값만 조용히 갱신하고 `UIA_NamePropertyId` 변경 이벤트를 발송하지 않아, 작업 중 스크린 리더가 창 제목을 임의로 반복 낭독하는 문제를 원천 차단합니다.
- `UIA_NamePropertyId` 변경 이벤트는 다중 탭 환경에서 사용자가 명시적으로 다른 탭으로 전환할 때만 1회 발생합니다.

### 4.5 접근성 모드 (`AccessibilityMode`)
| 모드 | 동작 |
|---|---|
| `StandardUia` (기본값) | `O(viewport)` UIA `ITextProvider2` + 폭주 보호된 `TextChanged` / `TextSelectionChanged` 이벤트 제공 |
| `ReviewOnly` | 자동 `TextChanged` 이벤트를 끄고 캐럿/선택 이동 및 키보드·마우스·리뷰 탐색만 제공 |

---

## 5. 창 관리, 화면 크기 및 Windows 셸 통합

### 5.1 화면 크기 제한 및 중앙 배치 (`src/config.rs`, `src/app.rs`)
- **화면 크기 제한 (`limit_screen_size`, 기본값: 활성)**:
  - 기본 크기 `24줄 × 80열`(`initial_rows = 24`, `initial_cols = 80`)을 기준으로 창 최대 추적 크기(`WM_GETMINMAXINFO`)와 뷰포트 그리드 크기를 제한합니다.
  - 설정에서 제한을 해제하거나 행(`5`–`200`)/열(`20`–`400`) 수를 자유롭게 변경할 수 있습니다.
- **화면 가운데 위치 (`center_on_screen`, 기본값: 활성)**:
  - 시작 시 또는 글꼴·크기 설정 변경 시 현재 모니터의 작업 영역(`MONITORINFO.rcWork`, 작업 표시줄 제외) 중앙에 창을 자동 배치합니다.

### 5.2 멀티 탭, 기본 시작 디렉터리 및 셸 종료 정책 (`CloseOnExit`)
- 네이티브 Win32 탭 컨트롤(`WC_TABCONTROLW`)로 여러 셸 세션을 단일 창에서 관리합니다.
- **사용자 홈 디렉터리 기본 시작 (`src/pty.rs`)**: 최초 실행, 새 탭 열기, 종료 탭 재시작 시 `CreateProcessW`의 `lpCurrentDirectory`에 사용자 홈 디렉터리(`USERPROFILE` → `HOMEDRIVE`+`HOMEPATH` → `HOME`)를 전달하여 프로그램 설치 폴더가 아닌 사용자 홈 디렉터리에서 시작합니다.
- 시작 셸/명령이 종료되었을 때의 동작을 설정으로 제어합니다:
  - `Always` (기본값): 탭을 즉시 닫고, 마지막 탭이면 프로그램도 자동 종료.
  - `OnlyOnCleanExit`: 종료 코드가 `0`일 때만 닫고, 오류 종료 시 출력 확인을 위해 유지.
  - `Never`: 종료 후에도 탭을 유지하며 종료 코드 안내 배너를 표시 (`Enter` 키로 즉시 재시작 가능).

### 5.3 제목 표시줄·작업 표시줄·작업 관리자 통합 (`build.rs`, `res/`)
- **초기 프로파일 제목 및 하위 프로세스 제목 우선 정책 (`STARTUPINFOW.lpTitle`)**:
  - `CreateProcessW` 호출 시 `STARTUPINFOW.lpTitle`에 셸별 프로파일 이름(`Windows PowerShell`, `PowerShell`, `명령 프롬프트`/`Command Prompt`, `WSL`, `SSH`, 또는 실행 파일명)을 전달하여, ConPTY(`conhost.exe`)가 `C:\Windows\System32\...exe` 같은 원시 실행 파일 경로를 초기 제목으로 방출하는 현상을 원천 방지합니다.
  - 하위 프로세스(PowerShell, Windows `ssh.exe`, 원격 셸, Vim/tmux 등)가 `SetConsoleTitleW` 또는 `OSC 0/2/30`으로 명시적 제목을 전달하면 탭 이름과 창 제목에 즉시 반영하고, 전달된 제목이 없거나 비어 있으면 프로파일 이름으로 폴백합니다.
- **창 제목 형식**: 수신된 제목을 `"제시된 제목 - ClearTerm"`으로 표시하며, 제목이 비어 있거나 이미 접미사가 포함된 경우 중복 없이 `"ClearTerm"`으로 정리합니다. 동일 제목에 대한 중복 `SetWindowTextW` 호출은 캐싱으로 차단합니다.
- **Win32 PE 리소스 내장**:
  - `build.rs`가 Windows SDK `rc.exe`로 `res/clearterm.rc`를 컴파일해 실행 파일에 직접 링크합니다.
  - `VS_VERSION_INFO`(`FileDescription = "ClearTerm"`, `ProductName = "ClearTerm"`, 영문 `0409` 및 한국어 `0412` 코드페이지)를 내장하여 Windows 11 작업 표시줄(단추 결합 모드: `ClearTerm - 1개의 실행 중인 창`, 미결합/미리보기/Alt+Tab: `제시된 제목 - ClearTerm`)과 작업 관리자 프로세스 목록에서 실행 파일명(`clearterm.exe`) 대신 `"ClearTerm"`으로 바르게 표시됩니다.
  - 다중 해상도 아이콘(`16×16`, `32×32`, `48×48` `clearterm.ico`)과 Common Controls v6 + PerMonitorV2 매니페스트(`clearterm.manifest`)를 내장합니다.

---

## 6. 국제화 (i18n) 및 설정 규격

### 6.1 언어 리소스 (`src/i18n.rs`)
- 모든 UI 문자열(메뉴, 설정 대화상자, 탭 접두사, 종료 안내, 오류 메시지, 정보 창)을 한국어(`KO`)와 영어(`EN`) 정적 리소스 테이블로 분리했습니다.
- 기본값 `Auto`는 Windows 시스템 UI 로케일(`GetUserDefaultUILanguage()`)을 조회하여 한국어(`0x12`)면 한국어를, 그 외 미지원 로케일은 영어를 기본값으로 적용합니다.
- 설정 대화상자에서 `Auto` / `한국어` / `English`를 선택하면 메뉴와 UI에 즉시 반영됩니다.

### 6.2 설정 파일 (`%APPDATA%\ClearTerm\config.ini`)
네이티브 Win32 모달 설정 대화상자(`src/settings_dlg.rs`, `IsDialogMessageW` 및 고유 Alt 니모닉 지원, 모니터 중앙 배치)에서 편집하고 INI 파일로 영구 저장합니다.

| 키 | 기본값 | 설명 |
|---|---|---|
| `default_shell` | 자동 감지 (`pwsh.exe` → `powershell.exe` → `cmd.exe`) | 기본 시작 셸 |
| `font_family` | `Consolas` | 고정폭 글꼴 이름 |
| `font_size` | `11` | 글꼴 크기 (`7`–`48`) |
| `scrollback_lines` | `5000` | 스크롤백 보관 줄 수 (`100`–`100000`) |
| `theme` | `classic_dark` | 색상 테마 (`classic_dark`, `high_contrast_black`, `high_contrast_white`, `classic_light`) |
| `accessibility_mode` | `standard` | 접근성 모드 (`standard`, `review_only`) |
| `bell_mode` | `audible` | 벨 알림 (`audible`, `visual`, `both`, `none`) |
| `close_on_exit` | `always` | 셸 종료 시 동작 (`always`, `clean`, `never`) |
| `language` | `auto` | 표시 언어 (`auto`, `ko`, `en`) |
| `limit_screen_size` | `true` | 화면 크기 제한 활성화 여부 |
| `initial_cols` | `80` | 기본/최대 열 수 (`20`–`400`) |
| `initial_rows` | `24` | 기본/최대 행 수 (`5`–`200`) |
| `center_on_screen` | `true` | 시작/크기 변경 시 화면 중앙 배치 |
| `copy_on_select` | `false` | 마우스 드래그 선택 즉시 복사 |
| `right_click_paste` | `true` | 우클릭 붙여넣기 |

---

## 7. 단축키 및 CLI 실행 규격

### 7.1 주요 단축키
| 단축키 | 동작 |
|---|---|
| `Ctrl+Shift+T` | 새 탭 열기 (기본 셸) |
| `Ctrl+Shift+W` | 현재 탭 닫기 |
| `Ctrl+Tab` / `Ctrl+Shift+Tab` | 다음 / 이전 탭 전환 |
| `Alt+1` ~ `Alt+9` | 해당 번호 탭으로 즉시 이동 |
| `Ctrl+Shift+C` / `Ctrl+Insert` | 선택 영역 복사 |
| `Ctrl+Shift+V` / `Shift+Insert` / 우클릭 | 붙여넣기 (Bracketed Paste 지원) |
| `Shift+PageUp` / `Shift+PageDown` / `Shift+Home` / `Shift+End` / 마우스 휠 | 스크롤백 탐색 |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0` | 글꼴 확대 / 축소 / 기본 크기 |
| `Ctrl+,` | 설정 대화상자 열기 |
| `Ctrl+Shift+A` | 접근성 모드 전환 (`StandardUia` ↔ `ReviewOnly`) |
| `Enter` (종료 유지 탭에서) | 종료된 셸 재시작 |

### 7.2 CLI 실행 방식
- `clearterm.exe`: 설정된 `default_shell`로 시작.
- `clearterm.exe <명령> [인수...]` 또는 `clearterm.exe -- <명령> [인수...]`: 지정한 셸이나 명령(예: `clearterm.exe cmd.exe`, `clearterm.exe ssh user@host`)을 첫 탭으로 즉시 실행.

---

## 8. 모듈 구성 및 품질 검증

### 8.1 소스 구조
- `build.rs`, `res/`: Win32 버전 정보(`clearterm.rc`), 아이콘(`clearterm.ico`), 매니페스트(`clearterm.manifest`) 컴파일 및 링크
- `installer/clearterm.iss`: Inno Setup 6 기반 x64 설치 스크립트(한국어/영어 자동 지원, 사용자/전체 설치 모드, 기존 설치 자동 감지 및 업데이트 모드, 선택적 `PATH` 등록·제거, GPLv3 라이선스·제3자 고지·`CHANGELOG.md` 포함)
- `CHANGELOG.md`, `docs/releases/v<version>.md`: 전체 버전 변경 이력 및 버전별 릴리스 노트
- `scripts/build-release.ps1`, `scripts/build-installer.ps1`: 로컬 빌드 경로 리매핑 릴리스 빌드 및 설치 프로그램·포터블 ZIP·`SHA256SUMS.txt`·버전별 릴리스 노트 일괄 생성 스크립트
- `src/main.rs`: 진입점, CLI 파싱, 기본 `TERM`/`COLORTERM` 설정, PerMonitorV2 DPI, COM 초기화, 패닉 훅
- `src/app.rs`: 메인 프레임·탭 바·뷰포트 Win32 메시지 루프, 단축키, IME, 클립보드, 제목/창 크기/중앙 배치 관리
- `src/pty.rs`: Windows ConPTY 세션, `PeekNamedPipe` 배칭, 종료 감시 스레드
- `src/terminal/`: `color.rs`, `cell.rs`, `grid.rs`, `parser.rs`, `snapshot.rs`, `tests.rs`
- `src/input.rs`: Win32 VK → VT/xterm 키·마우스·붙여넣기 인코더
- `src/renderer.rs`: PuTTY 방식 GDI `ExtTextOutW` 직접 렌더러 및 테마
- `src/uia.rs`: `O(viewport)` Bounded UIA (`ITextProvider`, `ITextProvider2`, `ITextRangeProvider`) 및 이벤트 제어
- `src/tab.rs`: 탭 세션 상태 및 `BurstController`
- `src/config.rs`, `src/settings_dlg.rs`, `src/i18n.rs`: 설정 영속화, 네이티브 모달 설정 UI, 한국어/영어 다국어 리소스

### 8.2 자동화 검증 기준
모든 변경 후 다음 명령으로 회귀 검증을 통과해야 합니다.
- `cargo test --offline`: VT 에뮬레이션, 응답 큐 상한·실시간 스크롤백 축소, `ClassicDark` 전경/배경/Bold 색상 분리, 한글/전각 UTF-16 정렬 및 더블클릭 단어 선택, OSC 제목·세미콜론·제목 스택, `Ctrl+Space`·`Alt+[/]`/제어 키 인코딩, 실제 ConPTY 입출력·홈 디렉터리 시작·종료 코드 감지, UIA 포커스 복귀·행 탐색·이름 비변경·Enter 프롬프트 낭독 억제·외부 COM 범위 거부, `BurstController`, 화면 크기 제한·중앙 배치·DPI 스케일링, 설정 원자적 저장, 다국어 로케일 감지 등 32개 단위/통합 테스트.
- `cargo build --release --offline` (또는 `.\scripts\build-release.ps1`): 경고 0건 릴리스 빌드 및 PE 버전 리소스/아이콘 내장 확인.

### 8.3 라이선스 정책
- **프로젝트 라이선스**: `GNU General Public License v3.0 or later` (`GPL-3.0-or-later`, [LICENSE](../LICENSE)).
- **의존성 및 툴체인 호환성**: 모든 직접·전이 Rust 크레이트가 `MIT OR Apache-2.0`(빌드 전용 `unicode-ident`는 `(MIT OR Apache-2.0) AND Unicode-3.0`)이며, Windows OS DLL 및 MSVC/Windows SDK 구성 요소는 GPLv3 제1조 System Libraries 예외에 해당합니다([THIRD_PARTY_LICENSES.md](../THIRD_PARTY_LICENSES.md)).
