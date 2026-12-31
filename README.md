# ImageZipMerger

ZIP·CBZ 파일과 폴더에서 이미지를 골라 하나의 ZIP으로 합치는 Windows 64비트 앱입니다. Rust로 구현한 2.0.0에서는 회차 목록, 썸네일 갤러리, 큰 미리보기를 함께 볼 수 있습니다.

**[Windows용 2.0.0 다운로드](https://github.com/lazyxerus-crypto/ImageZipMerger/releases/download/v2.0.0/ImageZipMerger-2.0.0-win64.zip)** · [릴리즈](https://github.com/lazyxerus-crypto/ImageZipMerger/releases/tag/v2.0.0) · [빌드 안내](BUILD.md)

## 시작하기

1. 배포 ZIP을 전부 풀고 같은 폴더에 있는 ImageZipMerger.exe를 실행하세요. libvips-42.dll이 필요합니다.
2. ZIP·CBZ 또는 폴더를 창으로 끌어 놓으세요. 폴더 하나에 속한 하위 폴더 이미지는 한 회차로 합쳐지며 경로와 파일명의 숫자 순서로 정렬됩니다.
3. 회차나 이미지를 선택하고 드래그하거나 Alt+↑/↓로 순서를 바꾸세요. Ctrl·Shift로 여러 장을 고르고 Delete로 제외하거나 Ctrl+Z로 복원할 수 있습니다.
4. 설정에서 A4 세로 또는 가로를 선택하세요. 원본 비율을 유지하면서 모든 칸에 같은 방향을 적용합니다.
5. Ctrl+S로 저장하세요. 편집 순서대로 연속 번호를 붙이고 원본 이미지 데이터를 재인코딩 없이 복사합니다.

**원본 보호**  저장 후 원본 휴지통 이동은 기본으로 꺼져 있습니다. 켜면 저장 성공 후 원본 압축파일 전체와 폴더에서 불러온 이미지가 휴지통으로 이동합니다. **편집에서 제외한 이미지도 포함됩니다.** 원본을 보관하려면 이 옵션을 끄고 새 이름으로 저장하세요.

## 지원 범위

- JPG, JPEG, PNG, BMP, GIF, TIFF, WebP, AVIF. GIF는 정지 미리보기로 표시합니다.
- 암호화 ZIP, RAR, 7Z는 지원하지 않습니다.
- [한국어 사용 방법](사용방법.txt) · [성능 측정과 검증 결과](성능검증.md) · [변경 이력](CHANGELOG.md)
- 기존 C# 버전은 [v1.11](https://github.com/lazyxerus-crypto/ImageZipMerger/tree/v1.11)에서 확인할 수 있습니다.
