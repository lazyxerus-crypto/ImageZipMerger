# ImageZipMerger 2.1.0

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
