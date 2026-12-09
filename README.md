# legalize-kr / compiler

[legalize-kr/legalize-pipeline]이 만드는 `.cache/` 디렉토리를 입력으로 받아
법령(`legalize-kr`), 판례(`precedent-kr`), 행정규칙(`admrule-kr`),
자치법규(`ordinance-kr`) bare Git 저장소를 직접 써내는 Rust 컴파일러
모음입니다. 각 도메인이 한 Cargo workspace 안에 멤버 크레이트로
공존합니다.

[legalize-kr/legalize-pipeline]: https://github.com/legalize-kr/legalize-pipeline

## Workspace 구조

```
compiler/
├── Cargo.toml         # virtual workspace
├── Cargo.lock         # 단일 lockfile
├── admrules/          # 행정규칙 컴파일러 (binary: admrule-kr-compiler)
├── laws/              # 법령 컴파일러 (binary: legalize-kr-compiler)
├── ordinances/        # 자치법규 컴파일러 (binary: ordinance-kr-compiler)
└── precedents/        # 판례 컴파일러 (binary: precedent-kr-compiler)
```

멤버별 README는 역할이 다릅니다. `*/README.md`는 컴파일러 사용·개발 문서이고,
`*/assets/README.md`는 컴파일 결과 저장소의 루트 `README.md`로 포함되는
원본입니다.

| 도메인 | 컴파일러 README | 결과 저장소 README 원본 |
|--------|-----------------|--------------------------|
| 법령 | [`laws/README.md`](laws/README.md) | [`laws/assets/README.md`](laws/assets/README.md) |
| 판례 | [`precedents/README.md`](precedents/README.md) | [`precedents/assets/README.md`](precedents/assets/README.md) |
| 행정규칙 | [`admrules/README.md`](admrules/README.md) | [`admrules/assets/README.md`](admrules/assets/README.md) |
| 자치법규 | [`ordinances/README.md`](ordinances/README.md) | [`ordinances/assets/README.md`](ordinances/assets/README.md) |

시행일 기준 이력의 부칙 해석 규칙과 개별 사례는 [시행일 예외 기록](docs/enforcement-date-exceptions.md)에 기록합니다.
그 기록의 사례와 이전 결과를 표로 정리한 날짜 기록은 [시행일 예외 사례와 이전 결과](docs/enforcement-date-exceptions-2.md)에 있습니다.
LLM 시행일 판단에서 발견한 사례는 [LLM 시행일 판단 기록](docs/llm-date-judgment-findings.md)에 따로 있습니다.

## 빠른 시작

```bash
# 워크스페이스 전체 빌드 (네 컴파일러 바이너리 동시 산출)
cargo build --workspace --release

# 법령 컴파일
./target/release/legalize-kr-compiler ../.cache -o ./output.git

# 판례 컴파일
./target/release/precedent-kr-compiler ../.cache/precedent -o ./precedent-output.git

# 행정규칙 컴파일
./target/release/admrule-kr-compiler ../.cache/admrule -o ./admrule-output.git

# 자치법규 컴파일
./target/release/ordinance-kr-compiler ../.cache/ordinance -o ./ordinance-output.git

# 공통 점검/메타데이터 옵션
./target/release/legalize-kr-compiler ../.cache --validate
./target/release/precedent-kr-compiler ../.cache/precedent --manifest ./manifest.json
```

네 컴파일러 모두 기본 출력은 bare Git 저장소이며, `-o/--output`을 생략하면
`output.git`에 씁니다. `--validate`는 저장소를 쓰지 않고 JSON 점검 결과만
표준 출력으로 내보내며, `--manifest`는 빌드 결과의 `HEAD`와 엔트리 수를 JSON으로
기록합니다. `--validate --manifest`가 쓰는 manifest에는 date_index가 없고, 원
컴파일러의 manifest와 같은 형태입니다. enforcement 빌드의 `--validate`는
`--manifest`를 요구하며 date_index 없는 manifest를 씁니다. 행정규칙/자치법규
컴파일러의 기존 Markdown tree 출력은 `--tree`로 사용할 수 있습니다.

## 디스크 기반 시행일 빌드

법령, 행정규칙과 자치법규의 `enforcement` 빌드는 원천 목록을 만든 뒤 identity별로 날짜 계획을 조립합니다.
컴파일러는 본문과 판정 근거를 출력 경로의 형제 디렉터리 `.<출력이름>.plan-<pid>-<시각>`에 저장합니다.
원천을 다시 읽을 때 최초 SHA-256과 다르면 빌드를 실패시킵니다.
자치법규 reader는 경로와 사본을 확정한 뒤 다시 쓰지 않는 해석 메타데이터를 버립니다.
공유 build는 reader를 소유하며 마지막 고정점 검증 뒤 원천 목록과 reader를 해제합니다.
작업자는 상한이 있는 채널로 결과를 보내고 수신자는 완료한 identity를 즉시 적용합니다.
모든 작업자를 회수하고 오류를 판정한 성공 회차만 다음 단계로 넘깁니다.
원천과 판본 기록, 두 순위와 본문 최초 등록은 계획 저장소의 SQLite에 둡니다.
정렬은 기존 comparator와 같은 binary key를 쓰고 순서는 DB cursor로 읽습니다.
SQLite 연결은 하나이며 페이지 캐시 설정 예산은 8 MiB, mmap 설정은 0입니다.
transaction은 직렬화 입력 8 MiB마다 나누며 이를 넘는 단일 기록은 따로 처리합니다.
내부 순간 물리 디스크 peak는 측정하지 않으며 전체 RSS와 디스크 여유는 별도로 판정합니다.
기본 공포일 빌드와 `--validate`는 기존 전체 메모리 경로를 유지합니다.
설계와 받아들임 기준은 [디스크 날짜 계획](docs/disk-date-plan.md)에 있습니다.

실행 중에는 stderr에 진행 줄을 씁니다.
identity 계획은 1000개마다 `P1: <처리 수>/<그 회차 대상 수> identities planned`, replay는 날짜 원천 10000개마다 `P3: <처리 수> dated sources replayed`를 씁니다.
진행 줄은 manifest, 진단 파일, Git 출력과 종료 코드를 바꾸지 않습니다.
실행은 stderr에 `run record: {JSON}`을 씁니다.
`compiler_max_rss_kib`는 컴파일러의 생애 최대 RSS이고, `children_max_rss_kib`는 `getrusage(RUSAGE_CHILDREN)`이 돌려준 회수한 자식들의 최대 RSS입니다.
Linux 기준 두 값의 단위는 KiB입니다.
Linux에서 vfork나 posix_spawn으로 띄운 자식은 exec 때 부모의 그때까지 최대 RSS를 물려받습니다.
그래서 `children_max_rss_kib`는 실제 Git 자식 사용량보다 크고 부모 최대값과 같을 수 있습니다.
Git 자식 각각의 메모리는 실행 중 `/proc/<pid>/status`의 `VmHWM` 표본으로 판정합니다.
본문 참조를 검증하는 Git `rev-list`와 `cat-file`은 실행 인자로 `core.packedGitWindowSize=16m`와 `core.packedGitLimit=128m`를 받습니다.
이 제한은 Git의 pack mmap에만 적용하며 전역 Git 설정이나 Rust writer의 pack 색인은 바꾸지 않습니다.
도달 커밋과 blob 식별자, SHA-256 검증은 그대로 수행합니다.
`plan_store_max_bytes`는 본문 파일과 임시 manifest의 기록량과 종료 시 관측한 저장소 파일 크기 합계 중 큰 값이며 단위는 바이트입니다.
종료 관측에는 남아 있는 DB와 journal을 포함하지만 삭제된 임시 파일과 내부 순간 물리 peak를 보장하지 않습니다.
`plan_store`와 `staging`은 실행이 생성하거나 생성하려 한 경로입니다.
해당 단계에 도달하지 않으면 경로는 null입니다.

정상 종료와 처리한 오류에서는 자기 계획 저장소만 지웁니다.
강제 종료가 남긴 경로는 다음 실행이 지우지 않습니다.
운영자는 해당 프로세스의 종료와 경로 소유를 확인한 뒤 잔여 경로를 처리해야 합니다.
기존 게시 순서와 오류 복구는 바꾸지 않았으며, 실행 기록만으로 자동 정리하지 않습니다.

## 날짜 기준 옵션의 구현 상태

법령, 행정규칙과 자치법규 컴파일러는
`--commit-date-basis promulgation|enforcement`를 받습니다. 기본값은 `promulgation`입니다.
`enforcement`는 `--manifest <path>`를 요구합니다.
새 빌드는 manifest의 `date_index`에 원천 판본과 occurrence별 날짜 및 순위를 기록합니다.
manifest를 생략한 공포일 빌드는 `<output>.date-index.json`에 index를 기록합니다.
기본 공포일 빌드는 기존 출력을 원래 컴파일러와 같은 방식으로 다룹니다.
저장소는 쓰기를 마친 뒤 기존 출력을 교체하고, 그 전에 실패하면 기존 출력이 남습니다.
index는 출력 쓰기가 성공한 뒤 이전 index를 지우고, 새 index를 임시 파일에 써서 rename으로 게시합니다.
그래서 낡은 index가 새 출력 옆에 남지 않습니다.
`enforcement` 빌드는 기존 출력 저장소나 index가 있으면 실패합니다.
세 컴파일러가 모두 같습니다.
기본 빌드의 `entries_total`은 기존 renderer 또는 계획의 항목 수입니다.
시행일 빌드의 `entries_total`은 날짜 계획에 전달한 원천 occurrence 수이며,
manifest의 `entries_total_basis`는 `source_occurrences`입니다.
이 수에는 계획에 전달하지 않은 파일이나 현행 snapshot 복원 항목이 들어가지 않습니다.
예를 들어 manifest의 count와 occurrence를 다음 명령으로 대조합니다.

```bash
jq '{entries_total, entries_total_basis, occurrences: ([.date_index.revisions[].occurrences | length] | add // 0)}' manifest.json
```
`--tree`는 행정규칙과 자치법규의 기본 공포일 빌드에서만 쓸 수 있습니다.

`enforcement` 빌드는 저장소 출력 경로 `<output>` 옆에 `<output>.label-date-applied.json` 진단 파일을 씁니다.
`--manifest`를 다른 곳에 두어도 이 파일은 manifest 옆이 아니라 `<output>` 옆에 생깁니다.
이 파일은 부칙 라벨 날짜가 공포일보다 늦어 라벨 날짜를 시행일로 적용한 판본의 목록입니다.
각 항목은 MST, 공포일, 라벨 날짜, 차이 일수와 라벨 원문을 담습니다.
목록이 비어도 파일을 쓰고, 기본 공포일 빌드는 이 파일을 쓰지 않습니다.
라벨 날짜 오타 같은 위험을 사람이 점검할 때 쓰는 진단 목록이며 판정에는 쓰지 않습니다.

행정규칙 캐시의 `retired` 폴더에서 같은 이름의 활성 사본이 있는 XML은 원래 컴파일러가 읽지 않던 사본입니다.
날짜 index를 만들 때 이런 사본의 XML을 파싱하지 못하면 빌드를 실패시키지 않고 그 사본을 index에서 뺍니다.
뺀 사본의 경로와 오류는 `date_index.unparsable`에 `{file, error}` 항목으로 남습니다.
활성 사본이 없는 retired 사본이 깨졌으면 원래처럼 빌드가 실패합니다.
두 날짜 기준이 같습니다.
법령과 자치법규의 `date_index.unparsable`은 항상 빈 배열입니다.

Git commit 시각은 1970-01-01보다 앞설 수 없어서, 1970년 이전 시행일의 commit은 모두 1970-01-01로 기록됩니다.
그래서 이런 날짜는 `git rev-list --before`로 찾을 수 없습니다.
`enforcement` 빌드는 날짜별 commit message에 시행일 `Effective-Date: YYYY-MM-DD`를 trailer로 남깁니다.
예를 들어 `git log --grep='^Effective-Date: 1960-08-10$'`로 그 날짜의 commit을 찾습니다.
consumer CLI의 날짜 조회(`--date`와 `--date-index`)는 index의 날짜를 쓰므로 이 제한을 받지 않습니다.
기본 공포일 빌드의 commit message에는 이 trailer가 없습니다.
`enforcement` 빌드의 판본 commit과 폐지 삭제 commit의 제목은 status가 `estimated`이면 ` (추정)`, `llm`이면 ` (LLM 판단)`으로 끝납니다.
본문은 `revision`, `event_date`, `status`, `reason` 줄, 빈 줄, 기본 빌드 commit과 같은 식별 줄, 빈 줄, `Effective-Date` trailer 순서입니다.
식별 줄은 trailer 문단에 들지 않습니다.
식별 줄은 자치법규가 `자치법규ID`와 `자치법규일련번호`, 행정규칙이 `행정규칙일련번호`와 `행정규칙ID`, 법령이 `법령MST`입니다.
`enforcement` 본문 frontmatter에는 `날짜판단상태`(index의 status), `법적시행일`(index의 `enforcement_date`), `검색배치일`(시행일이 있으면 시행일, 없으면 `exposure_date`), `시행일판단근거`(index의 reason)가 더해집니다.

`enforcement` 저장소의 첫 README commit은 기본 빌드와 같은 고정 날짜(2026-03-30 12:00 KST)를 씁니다.
날짜 조회는 commit 시각이 아니라 index의 snapshot 날짜를 씁니다.
자치법규의 `<부칙>`과 `<조문>`에 시행 문구가 없으면 `<제개정이유내용>` 안의 부칙 글을 같은 부칙 제목 판정과 같은 문장 규칙으로 읽습니다. 제목과 같은 줄에 있는 첫 문장도 읽습니다.
`<조문>`, `<부칙>`과 `<제개정이유내용>`이 모두 비어 있는 판본은 20일 기본값을 적용하지 않고 미해결로 둡니다.
같은 판본의 원 사본과 연혁(history) 사본은 표기와 메타데이터만 다르면(공백, 가운뎃점 문자 코드, 지자체기관명, 별표 첨부파일 키와 URL, 빈 요소) 하나로 합치고 연혁 사본을 씁니다.
내용이나 날짜가 다르면 두 사본 모두 미해결로 두고 reason에 사유를 적습니다.
공포일이 깨지고 시행일이 유효한 판본은 occurrence의 `undated_semantics`에 `공포일자`를 담습니다. 키가 없으면 빈 목록입니다.
날짜가 있는 판본(`confirmed`, `estimated`, `llm`)의 근거 `separate_application_timing`이 비어 있지 않으면 표지를 답니다. 이 목록은 부칙의 줄마다 주된 시행 문장을 빼고 남은 조각 가운데 `시행한다`나 `적용한다`를 담은 조각입니다. 주된 시행 문장 앞의 조 제목처럼 그 낱말이 없는 조각은 버리고, 주된 시행 문장 뒤 조각은 앞머리의 마침표와 공백을 뗍니다. 한 줄에서 남은 조각이 둘 이상이면 공백 하나로 잇습니다. 조문별 시행일 외에 경과조치, 적용례, 원문 줄바꿈에서 잘린 문장 조각이 들어갈 수 있습니다. 자치법규의 일부만 지목하는 단서로 주된 시행일을 정한 판본(compiler 이슈 9 규칙 2)은 단서 문장도 담습니다. 단서 문장은 단서 낱말부터 그 문장의 끝 마침표까지이고, 끝 마침표가 없으면 다음 조문 줄이나 부칙 제목 줄 앞까지입니다. 동사와 상관없이 담으며 원문의 줄바꿈을 그대로 둡니다. LLM 경로에서는 판단의 단서 인용(`proviso_quote`)을 원문에서 찾은 범위도 담으므로, 그 줄은 단서 낱말 없이 시작하거나 "시행하되"로 시작할 수 있고 인용이 끝나는 곳에서 끝납니다(예: 793244, 680711). 표지가 붙으면 index의 판본 항목에 `separate_application_timing: true`를 쓰고, `enforcement` 본문 frontmatter에 `별도적용시기: true`와 그 문장 목록 `별도적용시기문장`을 씁니다. 표지가 없는 판본에는 이 키들이 없습니다.
기본 공포일 빌드에서는 manifest를 출력 저장소 안에 두어도 됩니다.

행정규칙과 자치법규 컴파일러는 LLM 판단 원장을 읽는 `--llm-ledger <운영 폴더>`를 받습니다.
이 옵션은 `--commit-date-basis enforcement`에서만 받으며, 다른 기준과 함께 주면 `--llm-ledger requires --commit-date-basis enforcement` 오류로 끝납니다.
법령 컴파일러에는 이 옵션이 없습니다.
컴파일러는 `<운영 폴더>/ledger/<dataset>.json` 정본만 읽고 journal은 읽지 않습니다. 원장 형식이 맞지 않으면 빌드가 실패합니다.
컴파일러는 판단이 있고, 기계 검사를 통과했고(`adoptable`), 원장 policy와 같은 policy로 만든 항목 가운데 두 범주만 씁니다.
첫째는 파서가 날짜를 정하지 못한 판본의 판단입니다. 이 판단은 날짜를 줄 수 있고, 그 날짜를 쓴 판본의 status는 `llm`이며 본문 frontmatter에 인용 문장 `시행일근거문장`이 더해집니다.
둘째는 파서가 XML 시행일자 없이 정한 판본의 교차 확인입니다. 교차 확인 항목은 판단 때의 결과(`cross_check_at_judgment`)도 가져야 하며, 날짜를 주지 않습니다.
교차 확인 결과가 불일치(`disagree`)인 사본이 있으면 그 판본에서 파서가 날짜를 정한(`confirmed`, `estimated`) 사본은 모두 미해결이 됩니다(공포일이 없으면 undated).
컴파일러는 판단과 교차 확인의 근거를 index의 `date_evidence` 아래 `llm_judgment`(LLM 날짜를 고른 판단), `llm_not_applied`(판단을 쓰지 않은 사유), `llm_cross_check`(교차 확인 결과) 키로 남깁니다.
세 키는 `git-writer/src/date_index.rs`의 `resolve_rules_with`(`llm_judgment`, `llm_not_applied`), `check_llm_next_revisions`(`llm_not_applied`), `check_llm_cross`(`llm_cross_check`)가 넣습니다. 자기 부칙 누락 규칙(규칙 1)을 적용한 판본에는 `git-writer/src/own_addendum.rs`의 `apply_own_addendum`이 `llm_not_applied`를 넣습니다. 라벨 날짜 상한(`defer_late_label_dates`)이 날짜를 거두고 근거를 새로 만들어도, 판단을 쓰지 않은 사유(`llm_not_applied`)는 남깁니다. 어느 판본에 어느 키가 남는지는 이 함수들과 그 뒤의 처리가 정합니다.
원장을 준 빌드가 manifest에 date_index를 쓰면 그 `schema_version`은 2이고, `date_index.llm_ledger`에 원장의 상대 경로(`ledger/<dataset>.json`), SHA-256, policy, 보호 목록 SHA-256, 쓸 수 있는 판단 수(`usable_judgments`)와 교차 확인 수(`usable_cross_checks`)가 들어갑니다.
원장을 주지 않으면 원장을 읽지 않고 date_index의 `schema_version`은 1입니다.
판단 정책, 원장을 만드는 명령과 결정 근거는 [LLM 시행일 판단 정책](docs/llm-date-judgment.md)에 있습니다.

원문에 NUL(U+0000)이 있으면 날짜 규칙은 NUL을 지운 바이트를 읽습니다. 시행 문장을 모으는 부분과 공포번호를 읽는 부분이 여기에 듭니다.
자치법규 컴파일러는 본문 XML을 파싱할 때도 NUL을 지운 바이트를 씁니다.
원본 바이트는 바꾸지 않으며, 날짜 index의 `copy_id`와 LLM 원장 대조에 쓰는 SHA-256은 원본 바이트로 계산합니다.
판본의 날짜 해석이 성공하고 그 원문에 NUL이 있었으면 stderr에 `warning: removed <개수> NUL character(s) from <데이터셋> <식별자> <판본> before parsing` 경고가 나옵니다.
자치법규 원문 파일의 파싱이 성공하고 NUL을 지웠으면 stderr에 `warning: removed <개수> NUL character(s) from <파일 경로> before parsing` 경고가 나옵니다.
이 처리는 PR #13에서 들어왔습니다. 그 전에는 NUL이 시행 문장에 끼면 날짜 규칙이 그 문장을 읽지 못해 판본이 미해결로 남을 수 있었습니다.

부칙 해석 규칙(귀속, 라벨, 단서, 폐지제정 등)과 개별 사례의 정본은 [시행일 예외 기록](docs/enforcement-date-exceptions.md)입니다.
이 README의 규칙 문장과 그 문서가 다르면 그 문서를 따릅니다.

새 법령 후보 renderer는 기존 resolver가 결정한 날짜와 근거를 받습니다.
권위 날짜가 없으면 YAML null을 기록하고 원문 날짜를 별도 필드에 보존합니다.
기본 공포일 renderer는 기존 날짜 형식 검사를 유지합니다.
생성자는 index를 게시하기 전에 occurrence의 날짜, 상태와 rank를 검증합니다.

시행일 모드의 전체 검증은 아직 끝나지 않았습니다.
실제 consumer CLI의 양 기준 교차 조회와 전체 법적 규칙 검증이 남아 있습니다.
결정성, 게시 실패와 독립 검증도 별도로 확인해야 합니다.

## 별표 첨부 원문 렌더링

법령, 행정규칙, 자치법규 컴파일러는 `--attachments-dir <DIR>`을 받습니다(legalize-pipeline 이슈 13).
`<DIR>`은 pipeline이 별표 원문을 모으고 kordoc으로 변환한 첨부 캐시의 루트입니다. pipeline에서는 `LEGALIZE_ATTACHMENT_CACHE_DIR`, 없으면 `<CACHE_ROOT>/attachments`입니다.
이 옵션은 Python 빌드의 `--attachments`와 같은 결과를 냅니다. 기본 공포일 빌드와 시행일 빌드에 모두 적용됩니다.
행정규칙과 자치법규의 `--tree`와 `--validate`도 본문을 렌더링하므로 같은 캐시 검사를 거칩니다. 법령 `--validate`는 본문을 렌더링하지 않지만, 옵션을 주면 모든 첨부 항목의 기록을 같은 규칙으로 검사하고 손상이면 종료 코드 1로 끝납니다.
옵션을 주지 않으면 출력은 옵션이 생기기 전과 바이트 단위로 같습니다.

컴파일러는 키 디렉터리 `<DIR>/<shard>/<key>/`의 `meta.json`, `convert.json`, `converted.md`만 읽습니다.
원문 바이너리 `file.bin`은 읽지 않고, kordoc도 실행하지 않습니다. 수집과 변환은 pipeline의 `python -m <코퍼스>.attachments fetch|convert`가 맡습니다.
키는 첨부 항목의 `파일링크`(비어 있으면 `PDF링크`)에서 law.go.kr `flDownload.do` 링크의 `flSeq` 값을 문자열 그대로 꺼낸 것입니다. 링크 판정 규칙은 `git-writer/src/attachments.rs`의 `link_key`에 있습니다.
`<shard>`는 키의 마지막 세 글자이고, 키가 세 글자보다 짧으면 왼쪽을 `0`으로 채웁니다.

옵션을 주면 frontmatter `첨부파일`의 각 항목 끝에 다음 키가 이 순서로 붙습니다. 해당하지 않는 키는 쓰지 않습니다.

- `원문키`: 링크에서 꺼낸 키입니다. 링크를 판정할 수 없으면 쓰지 않습니다.
- `원문상태`: `링크오류`, `미수집`(`meta.json` 없음), `수집실패`, `수집됨` 가운데 하나입니다.
- `원문sha256`, `원문크기`, `원문형식`: 수집에 성공한 원문의 SHA-256, 바이트 수, 형식입니다. `원문크기`는 따옴표 없는 정수입니다.
- `원문실패사유`: 수집 실패 사유 코드입니다. `http_`와 숫자 세 자리, 또는 `too_many_redirects`, `redirect_off_host`, `network_error`, `too_large`, `unexpected_encoding`, `empty_body`, `truncated`, `html_error`, `text_error` 가운데 하나입니다.
- `변환상태`: 수집된 원문의 `미변환`(`convert.json`이 없거나 다른 원문의 기록), `변환실패`, `변환됨` 가운데 하나입니다.
- `변환실패사유`: 변환 실패 사유 코드입니다. `unsupported_format`, `converter_error`, `timeout`, `empty_output`, `output_too_large` 가운데 하나입니다.

`변환됨` 항목이 하나라도 있으면 본문 끝의 줄바꿈을 모두 떼고 `## 첨부` 절을 덧붙입니다.
`변환됨` 항목마다 frontmatter 순서로 `### <제목>` 줄과 `converted.md` 내용을 잇습니다. 제목의 줄바꿈은 공백 하나로 바꾸고, 제목이 비면 `<별표구분> <별표번호>`를 씁니다.
시행일 빌드도 같은 렌더 함수를 거치므로 `첨부파일` 항목과 `## 첨부` 절이 기본 빌드와 같습니다.

다음 경우에는 빌드가 실패합니다.

- `<DIR>`이 디렉터리가 아닙니다.
- `meta.json`이나 `convert.json`이 JSON 객체가 아니거나, 최상위 키가 중복되거나, pipeline 명세의 필드 표에 맞지 않습니다. 예를 들어 `schema`가 정수 1이 아니거나, `key`가 디렉터리 키와 다르거나, SHA-256이 소문자 hex 64자가 아니거나, `size`가 1 이상의 정수가 아니거나, `status`나 `format`이 정해진 값이 아니면 실패합니다. JSON의 `true`와 소수는 정수로 받지 않습니다. 표에 없는 키는 무시합니다.
- 실패 기록의 `reason`이 위 사유 코드가 아닙니다.
- 변환 성공 기록이 있는데 `converted.md`가 없거나, 크기나 SHA-256이 `convert.json`과 다르거나, UTF-8이 아닙니다.
- 없는 파일이 아닌 다른 이유로 기록 파일을 읽지 못합니다.

JSON 숫자는 serde_json의 `float_roundtrip` feature로 읽습니다. i64/u64 범위의 정수는 정수로 보존하고, 범위 밖 정수와 실수는 f64로 반올림합니다. 무한대로 넘치는 값은 추가 필드 안에서도 오류입니다. `-0`은 실수이므로 정수 필드에서 받지 않습니다. Python 기록 판독기도 같은 계약을 따릅니다.

한 데이터 저장소는 처음 빌드한 모드(옵션 켬 또는 끔)를 이후 모든 rebuild와 update에서 그대로 써야 합니다. 권장 순서는 fetch, convert, 그 다음 빌드입니다.
fetch, convert와 빌드를 같은 캐시에 동시에 돌리지 마세요. 빌드는 키 디렉터리의 `.lock`을 잡지 않으므로, 쓰는 도중의 기록을 읽으면 손상으로 멈추거나 섞인 상태를 렌더링할 수 있습니다.
Python 변환기와의 바이트 일치는 세 크레이트의 `tests/python_parity.rs`가 확인합니다. 법령 시험은 `laws.converter.law_to_markdown`을 subprocess로 부릅니다. 첨부를 켠 시험은 참조 저장소에 `core/attachments.py`가 있어야 합니다.
법령 frontmatter는 PyYAML과 serde_yaml이 각각 따옴표를 정합니다. 사유 값은 위 코드로 제한되므로 두 라이브러리가 같게 씁니다. `원문키`는 양쪽 모두 따옴표를 붙입니다.
남은 차이는 `원문sha256`뿐입니다. 값이 `0`으로 시작하고 8이나 9를 담은 숫자열이거나, `e` 하나를 낀 숫자열로 유한 실수가 되면 두 라이브러리의 따옴표가 다릅니다. 컴파일러는 이 경우를 따로 다루지 않습니다.

## CI 4종 게이트

이 포크(epruseal)는 사용자 결정(2026-12-08)으로 GitHub Actions를 껐습니다. 원격 CI 게이트는 없으므로 아래 게이트를 로컬에서 통과시켜 판정합니다.

push 전 다음 4종을 모두 로컬에서 통과시키세요:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --no-deps -- -D warnings
cargo shear
cargo test --workspace
```

Python parity 시험은 `LEGALIZE_PIPELINE_ROOT`로 참조 저장소를 받습니다.
시험은 임시 디렉터리에 입력과 출력을 만듭니다.
참조 저장소의 bytecode 쓰기를 막으려면 다음 환경을 사용하세요.

```bash
LEGALIZE_PIPELINE_ROOT=/path/to/legalize-pipeline PYTHONDONTWRITEBYTECODE=1 cargo test --workspace
```

`cargo-shear`가 없으면 해당 게이트는 미실행으로 기록합니다.
외부 oracle이 없어서 생략한 시험은 oracle 검증 통과를 뜻하지 않습니다.

## pre-commit 훅 활성화

`.githooks/pre-commit`에 `cargo fmt --check` 게이트가 있습니다. clone 또는
worktree 직후 한 번 실행해 활성화하세요:

```bash
git config core.hooksPath .githooks
```

---

*legalize-kr / compiler* is primarily distributed under the terms of both the
[Apache License (Version 2.0)] and the [MIT license]. See [COPYRIGHT] for
details.

[MIT license]: LICENSE-MIT
[Apache License (Version 2.0)]: LICENSE-APACHE
[COPYRIGHT]: COPYRIGHT
