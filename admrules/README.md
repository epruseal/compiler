# admrule-kr-compiler

[legalize-kr/legalize-pipeline]으로 만들어진 `.cache/admrule` 연혁 XML 캐시를
git history DB로 바꿔주는 컴파일러입니다. 이 프로그램은 국가법령정보센터 API를
직접 호출하지 않고, 이미 존재하는 캐시만 입력으로 받습니다.

[legalize-kr/legalize-pipeline]: https://github.com/legalize-kr/legalize-pipeline

## 사용법

```bash
admrule-kr-compiler <input_cache_dir> [-o <output_git_dir>] [--validate] [--manifest <path>]
```

기본 출력 경로는 `./output.git`입니다. 결과물은 bare repo이므로 내용을 보려면
clone해서 확인하면 됩니다.

```bash
admrule-kr-compiler ../.cache/admrule
git clone ./output.git ./admrule-kr
cd admrule-kr
```

출력 bare repo 경로를 직접 지정할 수도 있습니다.

```bash
admrule-kr-compiler ../.cache/admrule -o ./another.git
```

저장소를 쓰기 전에 캐시 상태만 JSON으로 확인하려면 `--validate`를 사용합니다.
빌드 결과의 `HEAD`와 엔트리 수는 `--manifest <path>`로 기록할 수 있습니다.
커밋 날짜 기준을 고르는 `--commit-date-basis`, 날짜 index와 `--llm-ledger`는 [루트 README](../README.md#날짜-기준-옵션의-구현-상태)에 있습니다.
별표 첨부 원문 캐시를 읽는 `--attachments-dir <DIR>`의 동작과 오류 조건은 [루트 README](../README.md#별표-첨부-원문-렌더링)에 있습니다.
매니페스트의 `entries_total`은 개별 발령과 최종 현행 트리에 적용할 파일 변경을 합한 처리 항목 수입니다. 완료 로그의 발령 수는 원천 일련번호별 이력 커밋만 셉니다.
기존 Markdown tree 디렉토리 출력이 필요하면 `--tree`를 사용합니다.

```bash
admrule-kr-compiler ../.cache/admrule --tree -o ./admrule-tree
```

## 동작 방식

2-pass로 동작합니다.

1. `{cache_dir}/*.xml`의 행정규칙 메타데이터와 본문을 읽어 revision entry를 만듭니다.
2. 원천의 `상위부처명`, `소관부처명`, `담당부서기관명`을 정규화해 저장소
   기관 경로를 결정합니다.
3. 경로 충돌 규칙을 적용해 출력 파일 경로를 확정합니다.
   - 기본 경로: `{기관경로...}/{행정규칙종류}/{행정규칙명}/본문.md`
   - 충돌 시: 행정규칙명에 `발령번호`, `행정규칙일련번호` 또는 두 값을 조합한
     접미사를 붙입니다.
4. 같은 행정규칙의 이력 identity는 `행정규칙ID`입니다. 값이 없을 때만
   `행정규칙일련번호`로 fallback합니다.
5. entry를 다음 순서로 정렬합니다.
   - `발령일자 asc`
   - `행정규칙일련번호 asc (numeric)`
   - `출력 경로 asc`
6. 정렬된 순서대로 Markdown과 commit message를 만들고 commit을 작성합니다.
   같은 identity의 개정으로 경로가 바뀌면 이전 경로의 파일을 함께 삭제합니다.
   폐지 코드 `200404`, `200410`은 해당 identity의 최신 경로를 삭제합니다.
   앞선 본문이 없는 독립 폐지는 파일 변경 없이 발령 이력에 기록합니다.
   `폐지제정`(`200407`)은 새 본문을 남깁니다.
7. 전체 Git 재빌드에는 `current_snapshot.json`이 필요합니다. 원천 API가 선택한
   현행판이 최종 HEAD에 남으며 시행 예정판도 발령일순 이력에 보존합니다.
   발령 이력의 마지막 트리와 현행 선택이 다르면 전체 차이를 목록 관측일의 단일 빌드 커밋으로 반영합니다.
   재빌드에 앞서 기존 저장소와 별도의 출력 경로를 지정합니다.
   필요한 상세 XML이 없거나 ID가 맞지 않으면 빌드를 중단합니다.
   `required_body_ids`에 기록된 현행 규칙의 본문과 원문 첨부가 모두 없을 때도 출력 생성 전에 중단합니다.

`current_snapshot.json`은 `admrules.fetch_cache`가 만드는 캐시 계약입니다.
`schema_version: 1`, 관측일 `observed_on`, ID별 일련번호 `rules`를 포함합니다.
목록에는 없지만 상세 API가 현행으로 확인한 자료는 `supplemental`에 근거를 남기고 보존합니다.
If the current list omits a rule, the pipeline probes its live detail.
An explicit no-result response adds `live_detail_no_result` to `excluded`.
The compiler preserves that revision in publication history and omits it from HEAD according to `rules`.
This exclusion does not establish legal repeal. The pipeline retries the detail on later runs.
`required_body_ids`는 본문 보존이 필요한 현행 ID 목록입니다. Python과 Rust가 같은 조건을 검사합니다.
이 필드가 없는 옛 스냅샷도 읽을 수 있지만, 복구 전에는 파이프라인으로 스냅샷을 다시 생성해야 합니다.
온라인 파이프라인은 게시 본문과 캐시가 다르면 원문을 다시 확인합니다. 오프라인 컴파일러는 API를 호출하지 않습니다.
목록에서 사라진 과거 XML은 `retired/`에 보관하며 컴파일 대상에 포함합니다.
동일 일련번호가 두 위치에 있으면 활성 캐시를 우선합니다.
YAML 문자열은 길이 때문에 줄을 나누지 않습니다. 줄바꿈과 제어 문자는
큰따옴표 문자열 안에서 이스케이프하며, Python과 같은 값과 바이트를 보존합니다.
전체 Git 재빌드에는 현행 목록이 필요합니다. 옛 캐시는 먼저 파이프라인으로 갱신합니다.
목록 없는 XML의 트리 렌더링 또는 `--limit` 표본은 발령순 이력을 보여줍니다.
원천 상세의 `현행여부=N`에는 폐지일이 없으므로 이 값으로 삭제 커밋을 만들지 않습니다.

## 파이프라인 전체 만들기와의 경로 차이

운영 저장소는 이 프로그램으로 만들고, 파이프라인의 매일 증분이 그 경로를 이어받습니다. 파이프라인의 전체 만들기(`admrules.import_admrules`, `admrules.rebuild`)로 만든 저장소로 운영 저장소를 바꾸지 마십시오. 이미 게시한 문서의 경로가 바뀝니다(legalize-pipeline 이슈 260). 이 프로그램의 배정 기준을 바꿔도 저장소를 다시 만들 때 경로가 바뀝니다.

같은 기관과 종류에서 여러 규칙이 한 이름을 쓰면 하나만 접미사 없는 이름을 받습니다. 기본 빌드(발령일 기준)의 현행 트리에서 누가 받는지의 기준이 파이프라인의 전체 만들기와 다릅니다. 본문은 같습니다.

- compiler는 현행 선택판끼리만 비교해, 일련번호가 문자열 순서로 가장 앞서는 규칙에 줍니다. 이력에서 붙은 접미사는 현행 트리에서 없어질 수 있습니다.
- 파이프라인의 전체 만들기는 폐지 판을 뺀 모든 판을 일련번호의 문자열 순서로 보아, 그 이름을 처음 쓴 규칙에 줍니다. 그 규칙이 이름을 더 쓰지 않아도 다른 규칙에 다시 주지 않습니다. 현행 문서에는 게시한 경로를 씁니다. 다만 `--commit` 없이 만들면서 현행판이 그 규칙의 마지막 판이 아니면 경로를 다시 배정하므로 접미사가 없어질 수 있습니다.

경로가 갈리는 대표적인 입력은 아래와 같습니다.

- 이름을 처음 쓴 규칙의 현행 문서가 그 경로에 없는 경우입니다. 폐지, 개명, 기관이나 종류의 변경, 현행 목록에서 빠짐이 여기에 듭니다. 두 규칙이 이름을 맞바꾼 것도 이 경우입니다. compiler는 접미사를 떼고 파이프라인은 남깁니다.
- 이름이 같은 두 규칙이 모두 현행이고, 이름을 처음 쓴 규칙의 현행판이 다른 규칙의 현행판보다 문자열 순서로 뒤인 경우입니다. 접미사 없는 이름을 받는 규칙이 서로 바뀝니다.

드물게 접미사끼리도 다를 수 있습니다. compiler는 이력에서 폐지 판의 이름도 세므로, 이력의 경로도 파이프라인과 다를 수 있습니다.

`tests/python_parity.rs`는 갈리는 입력에서 두 프로그램의 경로를 각각 고정하고, 갈리지 않는 입력에서는 경로까지 같은지 봅니다.

## 부칙

원천의 `<부칙내용>`을 문서의 본문 뒤 `## 부칙` 절에 원천 순서대로 옮깁니다(legalize-pipeline 이슈 247). 별표 첨부는 이 절 뒤에 옵니다.

- 앞뒤 공백을 떼고 NFC 정규화와 링크 이스케이프만 합니다. 부칙 안의 조, 항, 호는 제목이나 목록으로 바꾸지 않습니다.
- 빈 부칙은 건너뜁니다. 부칙이 없으면 절도 없습니다. 본문에 같은 글이 있어도 빼지 않습니다.
- 부칙은 본문이 아닙니다. `본문출처`와 `required_body_ids` 검사는 부칙을 세지 않습니다.
- 이 절은 시행일을 정하지 않습니다. 날짜 계획은 원천 XML의 부칙을 따로 읽습니다.
- 파이프라인의 `admrules/converter.py`와 결과가 바이트까지 같아야 합니다. 렌더링을 바꾸면 게시 저장소를 다시 만들고 파이프라인과 함께 바꿔야 합니다.

## 출력 특성

- 매 실행마다 fresh bare repo를 새로 만듭니다.
- branch는 `main`입니다.
- `HEAD`는 현행 스냅샷입니다. 폐지 전 본문은 Git history에 남습니다.
- 결과 저장소의 루트 `README.md`는 [`assets/README.md`](assets/README.md)를 사용합니다.
- commit author/committer는 `legalize-kr-bot <bot@legalize.kr>`입니다.
- 기본 공포일 빌드의 commit timestamp는 발령일자 기준 KST `12:00:00`입니다.
- `1970-01-01` 이전 날짜 또는 잘못된 날짜는 epoch 이전 commit을 피하기 위해 clamp합니다.

## 개발

```bash
# test
cargo test

# format
cargo fmt

# lint
cargo clippy

# release build
cargo build --release
```

&nbsp;

---

*admrule-kr-compiler* is primarily distributed under the terms of both the
[Apache License (Version 2.0)] and the [MIT license].

[MIT license]: ../LICENSE-MIT
[Apache License (Version 2.0)]: ../LICENSE-APACHE

원천이 본문 대신 `첨부파일명`과 `첨부파일링크`로 제공하는 문서는 원문 첨부를 보존합니다.
이 경우 `본문출처`는 `attachment-only`이며 Markdown 본문에도 원문 링크를 표시합니다.
별표만 있는 경우에는 본문 보존 조건을 충족하지 않습니다.
