# Changelog

All notable changes to **ClearTerm** are documented in this file.  
이 문서에는 **ClearTerm**의 모든 버전 변경 이력이 최신 버전 순으로 기록됩니다.

---

## [0.1.4] - 2027-01-01

### 안정성 및 버그 수정 (Fixed / Stability)
- **UIA `ITextRangeProvider` COM 다운캐스트 안전성 강화 (`src/uia.rs`)**:
  - 내부 전용 COM 마커 인터페이스(`IClearTermTextRangeMarker`)를 도입하여 `Compare`, `CompareEndpoints`, `MoveEndpointByRange`에서 외부 또는 마샬링된 프록시 `ITextRangeProvider`가 전달되더라도 정의되지 않은 동작(UB) 없이 안전하게 처리(`Compare` → `FALSE`, 엔드포인트 연산 → `E_INVALIDARG`)하도록 수정했습니다.
- **고해상도(High-DPI) 및 멀티 모니터 스케일링 완성 (`src/app.rs`, `src/settings_dlg.rs`)**:
  - 탭 표시줄 높이와 탭 글꼴을 현재 창 DPI에 맞춰 동적 스케일링하고, 창 외곽 크기 계산을 `AdjustWindowRectExForDpi` 기반으로 전환했습니다.
  - `WM_DPICHANGED` 수신 시 DPI·탭 글꼴·창 크기를 정확히 갱신하며, 설정 대화상자(`ClearTermSettingsDlg`) 역시 부모 창 DPI에 맞춰 컨트롤 크기·간격과 `Segoe UI` 글꼴을 비례 스케일링하고 닫힐 때 글꼴 핸들을 깔끔히 해제합니다.
- **마우스 드래그 캡처 해제 및 한글/전각 더블클릭 단어 선택 보강 (`src/app.rs`)**:
  - `WM_CAPTURECHANGED`를 처리해 드래그 도중 Alt+Tab·팝업 등으로 마우스 캡처를 잃어도 선택 상태가 고착되지 않도록 수정했습니다.
  - 더블클릭 단어 선택이 전각 한글/CJK 문자와 `WIDE_CHAR_SPACER` 연속 셀을 정확히 인식해 앞/뒤 절반 어디를 클릭해도 단어 전체와 전각 끝 열이 깔끔하게 선택됩니다.
- **ConPTY 하위 프로세스 트리 정리 및 백그라운드 스레드 잠금 안정성 보강 (`src/pty.rs`)**:
  - 각 ConPTY 세션에 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` Win32 Job Object를 연결해 탭 종료·프로그램 종료 시 손자 프로세스(`ssh`, `python`, `node` 등)까지 고아 프로세스 없이 일괄 종료되도록 개선했습니다.
  - PTY 읽기/종료 감시 스레드의 락 획득을 poison-safe로 전환하고, 명시적 `shutdown()` 이후 중복 `WM_APP_PTY_EXIT` 메시지가 전송되지 않도록 방지했습니다.
- **VT 응답 큐 상한, 스크롤백 즉시 반영, 설정 파일 원자적 저장 (`src/terminal/grid.rs`, `src/terminal/parser.rs`, `src/config.rs`, `src/app.rs`)**:
  - 원격 출력의 DSR/DA 쿼리 폭주에 대비해 `pending_responses` 큐를 최대 64개로 제한했습니다.
  - 설정 대화상자에서 `scrollback_lines`를 변경하면 실행 중인 모든 탭에 즉시 반영(초과 히스토리 정리 포함)됩니다.
  - `config.ini` 저장 시 임시 파일 기록 후 `MoveFileExW(MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH)`로 원자적 교체하여 비정상 종료 시 설정 파일 손상을 방지합니다.

### 성능 및 리소스 최적화 (Performance / Resource)
- **유휴 상태 CPU 깨어남 제거 및 무할당 접근성 변경 감지 (`src/terminal/snapshot.rs`, `src/tab.rs`, `src/app.rs`)**:
  - 상시 40ms 주기로 깨어나던 `TIMER_A11Y_SYNC`를 PTY 출력 발생 시에만 켜지고 안정화 후 자동 해제(`KillTimer`)되는 온디맨드 타이머로 전환해 유휴 CPU 웨이크업을 `0회/초`로 줄였습니다.
  - 실제 사용하지 않던 문자열 할당(`compute_speech_delta`) 대신 무할당 `compute_change_summary`를 사용하고, 쓰로틀 보류 중 텍스트 변경 이벤트가 누락되지 않도록 보강했습니다.
- **GDI 렌더링 프레임당 핸들·힙 할당 제거 (`src/renderer.rs`)**:
  - 밑줄·취소선·행 우측/하단 여백·비블록/비포커스 커서 테두리를 `ExtTextOutW(ETO_OPAQUE)` 기반 무핸들 채우기(`fill_solid_rect`)로 전환해 `paint()` 내 `CreateSolidBrush`/`DeleteObject` 호출을 완전히 제거했습니다.
  - UTF-16 실행 버퍼(`utf16_run`, `dx_run`)를 렌더러 내부에서 재사용해 프레임당 힙 할당을 제거했습니다.
- **단일 탭 제목 갱신 (`src/app.rs`)**:
  - PTY 출력 수신 시 전체 탭을 순회하던 `refresh_tab_titles()` 대신 출력이 발생한 해당 탭만 갱신하는 `refresh_single_tab_title()`을 호출하도록 최적화했습니다.

### 테스트 (Tests)
- 외부 COM `ITextRangeProvider` 거부(`test_uia_range_rejects_foreign_com_range_safely`), VT 응답 큐 상한·실시간 스크롤백 축소(`test_pending_responses_capped_and_live_scrollback_trim`), 설정 원자적 저장·재로딩(`test_config_atomic_save_and_reload`), 한글 전각/스페이서 더블클릭 단어 선택 및 DPI 스케일링(`test_double_click_word_selection_handles_wide_hangul_and_spacers`) 단위 테스트 4건을 추가했습니다(총 32개 테스트).

---

## [0.1.3] - 2026-12-28

### 개선 (Changed / Improved)
- **`ClassicDark` 기본 어두운 테마 16색 시인성 대폭 개선**:
  - **일반 전경색(`0m`, `31m`–`37m`)**: 검정 배경(`#000000`)에서 선명한 원색 느낌과 높은 명암비를 확보하도록 전경 전용 팔레트(`ansi_fg_override`)를 적용했습니다(Red `#E04040`, Green `#40E040`, Yellow `#E0E000`, Blue `#4A74FF`, Magenta `#E040E0`, Cyan `#40E0E0`, White/기본 전경 `#E0E0E0`).
  - **Bold / 밝은 색(`1m`, `90m`–`97m`)**: 일반 원색 전경과 뚜렷하게 구분되는 더 밝은 파스텔 톤으로 재조정했습니다(Gray `#909090`, Bright Red `#FF8080`, Bright Green `#80FF80`, Bright Yellow `#FFFF80`, Bright Blue `#8CB4FF`, Bright Magenta `#FF80FF`, Bright Cyan `#80FFFF`, Bright White `#FFFFFF`).
  - **배경색(`40m`–`47m`)**: 기존 짙은 원색을 그대로 유지해 컬러 배경 위 텍스트 대비가 떨어지지 않도록 분리 처리했습니다.

### 테스트 (Tests)
- `ClassicDark` 테마의 일반 전경·Bold 파스텔·배경색 분리를 검증하는 단위 테스트(`test_classic_dark_vivid_fg_pastel_bold_and_classic_bg`)를 추가했습니다(총 28개 테스트).

---

## [0.1.2] - 2026-12-27

### 수정 및 개선 (Fixed / Improved)
- **`Alt+[`, `Alt+]` 및 모든 `Alt+기호` Meta 키 전송 수정**:
  - 기존에 영문자·숫자만 처리하던 `Alt` 키 인코더를 확장하여 `Alt+[`(`ESC [`), `Alt+]`(`ESC ]`), `Alt+{`/`Alt+}`(`ESC {`/`ESC }`)를 비롯한 모든 표준 OEM 기호 키(`Alt+.`, `Alt+,`, `Alt+<`, `Alt+>`, `Alt+/`, `Alt+?`, `Alt+;`, `Alt+:`, `Alt+'`, `Alt+"`, `Alt+-`, `Alt+_`, `Alt+=`, `Alt++`, `Alt+\`, `Alt+|`, ``Alt+` ``, `Alt+~`)와 `Alt+Shift+0..9`(`!`–`)`)를 PuTTY/xterm 규격(`ESC <문자>`)으로 정확히 전송하도록 수정했습니다.
  - 페어링된 `WM_SYSCHAR`를 깔끔하게 소비해 Windows 오류 비프음 없이 동작합니다.

### 테스트 (Tests)
- `Alt+[`, `Alt+]`, `Alt+{`, `Alt+}`, `Alt+.`, `Alt+<`, `Alt+>`, `Alt+/`, `Alt+!` Meta 시퀀스 단위 테스트(`test_alt_brackets_and_symbols_encode_meta_escape`)를 추가했습니다(총 27개 테스트).

---

## [0.1.1] - 2026-12-27

### 개선 (Changed / Improved)
- **사용자 홈 디렉터리 기본 시작**: 프로그램 최초 실행, 새 탭 열기(`Ctrl+Shift+T` / 셸별 새 탭 메뉴), 종료된 탭 재시작 시 프로그램 설치 디렉터리가 아닌 **사용자 홈 디렉터리**(`%USERPROFILE%`, 폴백 `%HOMEDRIVE%%HOMEPATH%` → `%HOME%`)를 기본 작업 디렉터리로 시작하도록 개선했습니다.
- **설치 프로그램 업데이트 모드 지원**: Inno Setup 설치 프로그램이 기존 설치를 감지하면 이전 설치 모드(사용자/전체), 설치 경로, 언어, 추가 작업을 자동 유지하고 불필요한 라이선스·경로·작업 선택 단계를 건너뛰어 바로 업데이트를 진행하도록 개선했습니다(`DisableDirPage=auto`, `UsePrevious*`, 업데이트 모드 요약 표시).
- **버전 자동 동기화 및 릴리스 관리 체계 정비**:
  - `ClearTerm 정보(About)` 대화상자가 `Cargo.toml`의 패키지 버전(`CARGO_PKG_VERSION`)을 자동 반영하도록 개선했습니다.
  - 프로젝트 전체 변경 이력을 기록하는 `CHANGELOG.md`와 버전별 릴리스 노트(`docs/releases/v<version>.md`) 체계를 도입하고, `scripts/build-installer.ps1`가 해당 버전의 릴리스 노트를 자동 사용하도록 연동했습니다.

### 테스트 (Tests)
- 실제 ConPTY 세션이 사용자 홈 디렉터리에서 시작함을 검증하는 통합 테스트(`test_conpty_starts_in_user_home_directory`)를 추가했습니다(총 26개 테스트).

---

## [0.1.0] - 2026-12-27

### 최초 릴리스 (Added)
- **초고속 네이티브 Windows 터미널 코어**: Rust + 순수 Win32(GDI + ConPTY + Bounded UIA) 기반 단일 바이너리 아키텍처. 전용 PTY 읽기·종료 감시 스레드, `PeekNamedPipe` 동적 배칭(`<1ms` 대화형 입력, 60fps 폭주 제한), 불변 `Arc<ViewportSnapshot>` 락-프리 참조.
- **스크린 리더 친화적 접근성**:
  - 강제 음성 푸시(`UiaRaiseNotificationEvent`) 없이 스크린 리더 자체의 동적 내용 변경 읽기 설정(`NVDA+5`) 존중.
  - `O(viewport)` Bounded UIA `ITextProvider` / `ITextProvider2` / `ITextRangeProvider` 및 `BurstController` 폭주 보호.
  - 키보드 커서 이동, 마우스 탐색(`RangeFromPoint`/`GetBoundingRectangles`), NVDA 랩탑 모드(`NVDA+L`) 및 포커스 상실 후 복귀 재바인딩(`has_focus: AtomicBool`, `WM_ACTIVATE`, `UIA_AutomationFocusChangedEventId`).
  - 독립 뷰포트 자식 창 + PuTTY 방식 `ExtTextOutW(ETO_OPAQUE | ETO_CLIPPED)` 직접 렌더링으로 0번 행(맨 윗줄) 보존 및 한글 전각/캐럿 정밀 정렬.
  - PTY 입출력 중 불필요한 `UIA_NamePropertyId` 이벤트 및 `Enter` 직후 셸 프롬프트 중복 낭독 방지.
- **정확한 VT/xterm 에뮬레이션 & Windows SSH·Vim·tmux 호환**:
  - `vte` 상태 머신 기반 16/256/24-bit TrueColor, 대체 화면(`?1049`), `DECSTBM`, `DECAWM`, DEC 특수 그래픽, `?2026` Synchronized Output, `?2004` Bracketed Paste, `?1006` SGR 마우스.
  - 한글/CJK 전각(`unicode-width`), 결합 문자, Windows 한글 IME 조합창 실시간 추적.
  - `Ctrl+Space`/`Ctrl+@`/`Ctrl+2` → 단일 `0x00`(NUL), `Ctrl+_`/`Ctrl+/` → `0x1f`, `Ctrl+^` → `0x1e` 전송 및 `WM_CHAR` 누수 차단.
  - `OSC 0/1/2/30` 창 제목(세미콜론·UTF-8·`BEL`/`ST`·초기화) 및 `CSI 22/23t` 제목 스택, `TERM=xterm-256color`/`COLORTERM=truecolor` 기본 설정, `STARTUPINFOW.lpTitle` 프로파일 초기 제목.
- **네이티브 Win32 UX · 국제화 · 보안 · 배포**:
  - 네이티브 멀티 탭, 셸 종료 정책(`Always`/`OnlyOnCleanExit`/`Never`), 화면 크기 제한(기본 `24L × 80C`), 화면 중앙 배치(기본 활성), `%APPDATA%\ClearTerm\config.ini` 설정 저장.
  - 한국어/영어 다국어 리소스 및 Windows UI 로케일 자동 감지(미지원 언어 영어 폴백).
  - PE 버전 리소스(`VS_VERSION_INFO`), 전용 앱 아이콘, Common Controls v6 매니페스트 내장으로 작업 표시줄·작업 관리자 표시 개선.
  - Bracketed Paste 탈출 시퀀스(`ESC[201~`) 방어, 클립보드 `GlobalSize` 경계 검사, 로컬 빌드 경로 리매핑(`scripts/build-release.ps1`).
  - GNU GPLv3 (`GPL-3.0-or-later`) 라이선스 채택, `THIRD_PARTY_LICENSES.md` 고지, Inno Setup 6 x64 설치 스크립트 및 포터블 패키징(`scripts/build-installer.ps1`).
