# ClearTerm

> **안내 (AI 생성 프로젝트 명시 / AI-Generated Project Notice)**  
> 이 프로젝트의 소스 코드, 설계·기획 문서, 그리고 이 `README.md`를 포함한 모든 구성 요소는 전체적으로 AI에 의해 생성 및 개선되었습니다.  
> *This project—including its source code, design specification, and this `README.md`—is generated and iteratively improved by AI.*

**ClearTerm**은 PuTTY 수준의 초고속 반응성, 강제 음성 간섭 없는 정확한 스크린 리더 접근성(NVDA, JAWS, 내레이터, 센스리더), 그리고 정확한 VT100/VT220/xterm 터미널 에뮬레이션을 목표로 만든 **Windows 네이티브(Rust + Win32 GDI + ConPTY + Bounded UIA) 멀티 탭 터미널 에뮬레이터**입니다.

- 로컬 셸(`powershell.exe`, `pwsh.exe`, `cmd.exe`, `wsl.exe`) 및 OS 내장 `ssh.exe` 등 외부 CLI 클라이언트를 빠르고 안정적으로 호스팅하는 데 집중하며, 자체 SSH/Telnet/Serial 클라이언트는 포함하지 않습니다.
- 상세한 아키텍처와 기능 규격은 [기획·설계 문서 (docs/SPEC.md)](docs/SPEC.md), 전체 버전 변경 이력은 [CHANGELOG.md](CHANGELOG.md)에서 확인할 수 있습니다.

---

## 주요 특징

### 1. 대량 출력에서도 멈추지 않는 반응성 (PuTTY급 응답성)
- **전용 PTY 읽기·파싱 스레드 분리**: Windows ConPTY 출력을 별도 스레드에서 처리하고, UI 및 UIA 쿼리는 불변 `Arc<ViewportSnapshot>`만 락-프리(나노초)로 참조합니다.
- **동적 배칭 (`PeekNamedPipe`)**: 대화형 키 입력은 `<1ms` 즉시 반영하고, 대량 로그 폭주 시에는 화면 갱신을 최대 60fps로 조절해 `Ctrl+C`와 탭 전환이 절대 멈추지 않습니다.
- **O(viewport) Bounded UIA & Burst Controller**: UI Automation `DocumentRange`를 항상 현재 화면 크기로 제한하고 폭주 구간 이벤트를 자동 억제하여 수십만 줄이 출력되어도 스크린 리더가 멈추지 않습니다.

### 2. 스크린 리더 친화적 접근성 설계
- **강제 음성 푸시 없음**: `UiaRaiseNotificationEvent` 같은 강제 낭독을 사용하지 않고, 스크린 리더 자체의 동적 변경 내용 읽기 설정(예: `NVDA+5`)을 온전히 존중합니다.
- **정확한 탐색 및 포커스 복귀**: 키보드 커서 이동, 마우스 탐색(`RangeFromPoint`/`GetBoundingRectangles`), NVDA 랩탑 모드(`NVDA+L`) 및 행 단위 리뷰 탐색을 지원하며, 창 포커스를 잃었다가 복귀해도 즉시 재바인딩됩니다.
- **맨 윗줄 보존 & 한글 전각 정렬**: 탭 바와 터미널 뷰포트를 독립된 Win32 자식 창으로 분리하고 `ScrollWindowEx` 없이 `ExtTextOutW(ETO_OPAQUE | ETO_CLIPPED)` + 셀별 `lpDx`로 직접 그려 0번 행 누락 및 한글 전각 문자·캐럿 어긋남을 원천 차단했습니다.
- **불필요한 음성 간섭 차단**: PTY 입출력 중 불필요한 `UIA_NamePropertyId` 이벤트나 `Enter` 직후 셸 프롬프트 중복 낭독을 방지했습니다.

### 3. 정확한 VT/xterm 에뮬레이션 & Windows SSH·Vim·tmux 호환
- Alacritty의 `vte` 상태 머신(VT500 파서) 기반: 16색 / 256색 / 24-bit TrueColor, 대체 화면 버퍼(`?1049`), 스크롤 영역(`DECSTBM`), `DECAWM`, DEC 특수 그래픽, Synchronized Output(`?2026`), Bracketed Paste(`?2004`), SGR(`?1006`)/X10 마우스.
- `unicode-width` 기반 한글/CJK 전각 문자·결합 문자 처리 및 Windows 한글 IME 조합창 실시간 커서 추적.
- `Ctrl+Space` / `Ctrl+@` / `Ctrl+2` → 단일 `0x00`(NUL), `Ctrl+_` / `Ctrl+/` → `0x1f`, `Ctrl+^` → `0x1e`를 PuTTY/xterm과 동일하게 전송(`WM_CHAR` 누수 차단)하여 Cygwin 없이 Windows 기본 `ssh.exe`만으로도 Vim과 tmux를 정상 사용할 수 있습니다.
- `OSC 0/1/2/30` 창 제목(세미콜론·UTF-8·`BEL`/`ST`·초기화) 및 `CSI 22/23t` 제목 스택 지원, `TERM=xterm-256color` / `COLORTERM=truecolor` 기본 환경 변수 설정.

### 4. 네이티브 Win32 UX · 다국어 · 보안
- **네이티브 멀티 탭 & 셸 종료 정책**: `Always`(기본) / `OnlyOnCleanExit` / `Never`(종료 유지 탭에서 `Enter`로 재시작).
- **화면 크기 제한 & 중앙 배치**: 기본 `24줄 × 80열` 제한(해제 및 크기 변경 가능) 및 모니터 작업 영역 중앙 자동 배치.
- **한국어 / 영어 자동 지원**: Windows UI 로케일 자동 감지(미지원 언어는 영어 기본값) 및 설정에서 수동 전환 가능.
- **Windows 셸 통합**: `VS_VERSION_INFO`, 다중 해상도 아이콘, Common Controls v6 매니페스트 내장 및 `STARTUPINFOW.lpTitle` 프로파일 제목 적용으로 작업 표시줄·작업 관리자에 깔끔하게 표시됩니다.
- **최소 권한·보안**: 외부 네트워크 통신·텔레메트리·레지스트리 접근 없음. `OSC 52`·`CSI 21t` 미구현, Bracketed Paste 탈출 시퀀스(`ESC[201~`) 정제 및 클립보드 경계 검사 적용.

---

## 주요 단축키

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

---

## 설정 및 실행

설정은 `%APPDATA%\ClearTerm\config.ini`에 저장되며, 프로그램 내 메뉴 또는 `Ctrl+,`로 네이티브 설정 대화상자에서 변경할 수 있습니다.

```powershell
# 기본 셸로 실행
.\target\release\clearterm.exe

# 특정 셸 또는 명령으로 바로 실행
.\target\release\clearterm.exe cmd.exe
.\target\release\clearterm.exe -- wsl.exe
.\target\release\clearterm.exe -- ssh user@example.com
```

---

## 빌드 및 테스트

### 요구 사항
- Windows 10 / 11 (x64)
- Rust toolchain (`stable-x86_64-pc-windows-msvc`)
- Visual Studio Build Tools (MSVC 링커 및 Windows SDK `rc.exe`)
- Inno Setup 6 *(설치 프로그램 빌드 시 필요)*

### 명령어

```powershell
# 단위 / 통합 테스트 (ConPTY, VT 에뮬레이션, UIA 접근성 등)
cargo test

# 배포용 릴리즈 빌드 (바이너리 내 로컬 빌드 경로 자동 리매핑)
.\scripts\build-release.ps1

# Windows 설치 프로그램(Inno Setup 6) + 포터블 ZIP + SHA256SUMS 일괄 패키징
# (결과물은 dist/ 폴더에 생성)
.\scripts\build-installer.ps1

# 또는 표준 Cargo 릴리즈 빌드
cargo build --release
```

---

## 라이선스 (License)

- 이 프로젝트는 **GNU General Public License v3.0 or later (`GPL-3.0-or-later`)** 라이선스 하에 배포됩니다. 전문은 [LICENSE](LICENSE)를 참고하세요.
- 사용된 모든 의존성 크레이트(`MIT OR Apache-2.0`, 빌드 전용 `Unicode-3.0`)와 Rust 표준 라이브러리(`MIT OR Apache-2.0`), Windows/MSVC 시스템 라이브러리 예외에 대한 고지는 [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md)에 정리되어 있습니다.

