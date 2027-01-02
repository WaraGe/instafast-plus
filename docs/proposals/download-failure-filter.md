# 실패한 다운로드만 찾고 조회 오류 구분하기

우선순위 높음 · 구현 난이도 중간 · [조사 기준 76c51b8](https://github.com/WaraGe/instafast-plus/commit/76c51b805e094f190e0cfc4a20e07a9f1af8f756)

다운로드가 쌓여도 실패한 항목을 바로 찾고, 기록을 불러오지 못한 경우에는 ‘아직 다운로드가 없습니다’ 대신 조회 오류를 보여 준다.

## 현재 동작과 근거

- [downloads_drawer.rs L140–166](https://github.com/WaraGe/instafast-plus/blob/76c51b805e094f190e0cfc4a20e07a9f1af8f756/src/ui/downloads_drawer.rs#L140-L166) GTK 목록에서 최근 100건을 조회한다. 조회 오류가 빈 목록으로 바뀌어 신규 사용자 안내로 연결된다.
- [desktop.rs L2199–2213](https://github.com/WaraGe/instafast-plus/blob/76c51b805e094f190e0cfc4a20e07a9f1af8f756/src/ui/desktop.rs#L2199-L2213) 데스크톱 패널은 잠금이 풀린 상태에서 25건을 읽는다. 이 경로도 오류를 빈 배열로 바꾼다.
- [downloads.rs L119–143](https://github.com/WaraGe/instafast-plus/blob/76c51b805e094f190e0cfc4a20e07a9f1af8f756/src/vault/downloads.rs#L119-L143) 실패와 사용자 취소는 별도 상태다. 예전 문자열 error도 실패로 읽는다.
- [downloads.rs L813–842](https://github.com/WaraGe/instafast-plus/blob/76c51b805e094f190e0cfc4a20e07a9f1af8f756/src/vault/downloads.rs#L813-L842) 계정별 쿼리에서 최신순으로 정렬한 뒤 개수를 제한한다. 계정 ID가 비면 전체 계정 조회로 넘어가는 분기가 있다.

로컬 메모리 SQLite에 같은 계정의 완료 101건과 그보다 오래된 failed·error·cancelled 각 1건, 다른 계정의 실패 1건을 넣었다. 최신 25건 또는 100건을 먼저 자르면 실패가 0건이지만, 상태를 먼저 걸러 두 경우 모두 해당 계정의 실패 2건을 찾았다. 실제 계정은 사용하지 않았다.

## 비교 자료에서 가져올 점

Firefox 다운로드 관리에서 실패 상태가 드러나고 사용자가 다시 시도할 수 있다는 점을 참고했다. 첫 단계에서는 실패한 항목을 찾고 목록 조회만 다시 시도하게 한다. 파일 재요청은 하지 않는다.

## 구현 제안

1. 공통 저장소 계층에 계정 ID가 필수인 상태별 조회를 추가한다. 잠겨 있거나 ID가 비어 있으면 쿼리를 보내지 않는다. ‘실패만’은 LIMIT 앞에서 조건을 적용해 오래된 실패도 표시한다. 기존 행 매핑과 정렬을 유지한다.
2. GTK와 데스크톱 모두 전체·실패만 필터를 둔다. 정상적인 빈 목록, 실패 기록 없음, 조회 오류를 구분한다. 계정 전환·잠금 때 이전 목록과 늦게 도착한 결과를 폐기한다.
3. 오류 메시지에 경로·주소·원문 오류를 싣지 않는다. 기존 번역 체계에서 문구를 관리하고 키보드만으로도 목록 조회를 재시도할 수 있게 한다.

아래는 검토용 예시다. 실제 적용 전 최신 브랜치의 호출부와 타입을 다시 확인한다.

```sql
-- 실패 목록 전용 쿼리의 조건부. 기존 SELECT 열 목록을 유지한다.
WHERE account_id = ?1 AND status IN ('failed', 'error')
ORDER BY created_at DESC, id DESC
LIMIT ?2
```

## 다음 구현에서 확인할 조건

- [ ] 두 계정에 같은 시각의 기록을 섞고 25건·100건 밖의 실패도 조회한다. 사용자 취소는 제외한다.
- [ ] 저장소 읽기 실패 후 재시도하면 정상 목록으로 돌아간다. 다시 다운로드하거나 새 작업을 만들지 않는다.
- [ ] 잠금 중에는 이전 계정의 파일명·메시지·건수가 노출되지 않는다. 기존 전체 목록 순서도 보존한다.

## 참고 자료

- [Firefox 다운로드 관리](https://support.mozilla.org/en-US/kb/where-find-and-manage-downloaded-files-firefox)
- [gtk4-rs ListBox와 필터 갱신](https://gtk-rs.org/gtk4-rs/stable/latest/docs/gtk4/struct.ListBox.html)

이 PR에는 조사 문서 한 개만 포함한다. 예시는 직접 작성했으며 외부 소스나 바이너리를 가져오지 않았다. 제품에 적용하거나 배포하지 않았다.
