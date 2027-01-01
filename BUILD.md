# ImageZipMerger 2.2.0

Windows x64용 Rust 포트입니다. 기존 프로젝트 https://github.com/lazyxerus-crypto/ImageZipMerger 의 v1.11 동작과 아이콘을 기반으로 작성했습니다.

## 빌드

Windows x64, Rust stable (테스트 환경 1.101.0, x86_64-pc-windows-gnu), MinGW-w64 GCC 및 binutils(gcc, ar, dlltool, windres)가 필요합니다. PowerShell에서 이 폴더로 이동해 아래 명령을 실행합니다.

```powershell
$env:PATH = "$PWD;$env:PATH"
cargo test --locked --release
cargo build --locked --release
Copy-Item .\libvips-42.dll .\target\release\
.\target\release\ImageZipMerger.exe
```

CARGO_TARGET_DIR을 별도로 지정했다면 해당 경로를 사용합니다. libvips-42.dll은 기존 v1.11 배포본과 동일합니다. 실행 파일과 함께 라이선스 안내도 배포하세요.

## 구성

- src/main.rs — egui 화면, 회차와 이미지 선택, 순서 변경, 설정 및 저장 진행 상태
- src/drag.rs — 임시 순서와 선택 묶음, 이동 애니메이션과 취소 처리
- src/settings.rs — 대화상자별 경로, 창 배치와 표시 설정, 마우스 휠 입력
- src/data.rs — ZIP·CBZ와 폴더 입력, 파일 변경 검사, ZIP 쓰기와 재검증, 휴지통 처리
- src/preview.rs — libvips 미리보기, image 대체 디코더, 작업 스레드와 텍스처 캐시
- src/tests.rs — 파일, 순서, 비율, 이미지 형식 및 저장 회귀 테스트

일반 테스트에서는 휴지통 이동용 별도 테스트와 외부 샘플 벤치마크를 건너뜁니다. 직접 실행하려면 아래 명령을 사용하세요. 첫 명령은 임시 디렉터리에 만든 테스트 파일 세 개만 실제 휴지통으로 이동합니다.

```powershell
cargo test --release recycle_synthetic_only -- --ignored
# IZM_FIXTURES를 sample-jpg.zip, sample-webp.zip, sample-avif.zip과 samples 하위 폴더가 있는 테스트 경로로 설정
cargo test --release tests::bench -- --ignored --nocapture
```

비교용 fixtures 생성 코드는 benchmarks/Bench.cs에 있습니다. 기존 저장소의 커밋 1162cf58bfb562c63ab3ac2b8abdf4431b1eabb3의 ImageZipMerger.cs, ModernImage.cs, EpisodeListBox.cs와 함께 .NET Framework 64비트 csc로 /main:Bench 를 지정해 빌드합니다. System.Windows.Forms, System.Drawing, System.IO.Compression, System.IO.Compression.FileSystem 참조가 필요합니다. 빈 테스트 폴더에서 libvips-42.dll과 함께 실행하세요.

## 자동 업데이트와 복구

src/update.rs는 공식 GitHub Releases의 최신 update.json을 읽고 내장 공개키로 Ed25519 서명을 확인합니다. 더 높은 정식 버전의 x64 ZIP만 받아 크기, SHA-256, 폴더와 파일 구성을 확인합니다. 앱이 정상 종료하면 .izm-update 아래 복사본이 원래 프로세스 종료를 기다린 뒤 잠금과 서명, 파일을 다시 확인합니다. 기존 파일 네 개를 백업한 다음 실행 파일을 마지막에 교체합니다. 설치 결과를 검증하며 오류가 생기면 교체한 파일을 복구합니다. 새 버전의 UI 초기화 후 백업과 임시 배포 파일을 정리합니다. 잠금 파일 두 개는 유지합니다.

정전 등으로 교체가 중단되면 모든 창을 닫으세요. .izm-update 안에 pending이 남고 정상 실행되지 않으면 backup-0, backup-1, backup-2, backup-3을 각각 상위 폴더의 ImageZipMerger.exe, libvips-42.dll, Rust-Licenses.txt, THIRD-PARTY-LICENSE.txt로 복사하고 .izm-update를 다른 위치에 보관하세요. 백업이 불완전하면 공식 ZIP 전체를 새 폴더에 풀어 사용하세요. 개인 설정은 %APPDATA% 아래에 유지됩니다.

## 공식 배포 절차

1. Cargo.toml 버전과 Cargo.lock, 라이선스 및 문서를 갱신하고 위 테스트와 빌드를 실행합니다. 배포 ZIP은 ImageZipMerger-X.Y.Z-win64.zip으로 만들고 그 안에 ImageZipMerger-X.Y.Z/ 폴더와 위 네 파일만 둡니다.
2. 기존 서명 계정의 Windows PowerShell 7.4 이상에서 ./tools/sign.ps1 -Zip <ZIP 경로>를 실행합니다. ZIP 옆에 update.json이 생성됩니다. 서명 입력은 manifest 문자열의 UTF-8 바이트입니다. 이 서명은 Windows Authenticode와 별개입니다.
3. 서명키는 최초 한 번만 -Initialize로 만들며 현재 PC의 %LOCALAPPDATA%\ImageZipMerger-Signing\release-ed25519.dpapi에 현재 사용자 범위로 보호됩니다. 기존 키를 덮어쓰거나 저장소에 올리지 마세요. 해당 계정과 복구 수단을 안전하게 보관하세요. 키를 잃으면 기존 앱이 새 서명을 신뢰할 수 없어 수동 배포가 필요합니다.
4. 커밋을 태그 vX.Y.Z에 연결하고 Windows ZIP, git archive로 만든 소스 ZIP, update.json을 초안에 올립니다. 해시와 버전을 대조한 후 최신 정식 릴리즈로 게시합니다. CI에서는 테스트와 빌드만 수행합니다.
