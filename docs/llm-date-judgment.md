# LLM 시행일 판단 정책

이 문서는 compiler의 enforcement 모드에서 LLM이 정하거나 교차 확인하는 시행일의 정책을 적는다. 판단 결과는 원장 파일에 따로 저장하고, 이 문서는 판단 정책, 프롬프트, 대상 범주, 사용자 결정 보호 목록을 정한다. 정본 이슈는 epruseal/compiler#2다. 사례와 측정 기록은 [LLM 시행일 판단 기록](llm-date-judgment-findings.md)에, 파서 규칙의 예외와 사례는 [시행일 예외 기록](enforcement-date-exceptions.md)에 있다.

## 결정 근거

- `user-llm-remaining-judgment-20261116`(compiler#1 댓글 6908338952): 파서 규칙은 compiler#1 r25c에서 멈춘다. 파서가 정하지 못한 판본은 LLM이 판단한다. XML 시행일자 없이 파서가 정한 판본은 LLM이 교차 확인하고 날짜가 다르면 미해결로 돌린다. 사용자 결정으로 미해결로 둔 범주도 LLM이 판단한다. LLM 판단은 구별해 표시하고 따로 저장한다.
- `lead-user-decision-protection-20261116`: 판본을 지목해 날짜나 결과를 정한 사용자 결정의 판본은 보호한다(아래 보호 목록).
- `lead-compiler2-check-contract-20261116`: 기계 검사는 출처를 확인한다. 인용 문장이 이 판본의 시행일 문장인지는 LLM이 판단하고 정확도로 측정한다.
- `lead-compiler2-design-freeze-20261116`: 설계 확정.
- `user-compiler2-phase1-20261116`: 1단계(파서가 정하지 못한 판본의 판단)만 Sonnet 5.5 기본 effort로 실행한다. 교차 확인은 1단계 결과를 보인 뒤 따로 정한다. LLM은 문장에 적힌 날짜만 채택하고 기간 계산과 사본 선택을 하지 않는다. 교차 확인에서 날짜 없는 시행 문장만 찾으면 불성립으로 기록하고 파서 날짜를 둔다. 일일 수집 스크립트는 고치지 않는다.
- `user-compiler2-shunt-path-20261116`: 실행 환경이 정한 사용자 구독 게이트웨이 경유를 인정한다. 유료 API 키(ANTHROPIC_API_KEY)는 쓰지 않는다.
- `lead-compiler2-f3-20261116`: 실행 policy가 원장 policy와 다르면 명시 인자 없이는 실행하지 않는다.
- `lead-compiler2-line-end-20261116`: 줄 끝은 문장 끝이 아니다(2026-11-09 사용자 결정과 같다).
- `lead-compiler2-a2-a3-20261117`: 실행기는 직전 멈춤과 다른 키 묶음에서 멈춘 실패를 실패 수에서 뺀다. 같은 키 묶음에서 다시 멈추면 뺀 실패까지 다시 센다. 세 번째 같은 멈춤 뒤에는 그 대상을 날짜 없는 `failed` 항목으로 남기고 건너뛴다. 유료 API 키 거부는 모든 호출 경로(run, one, 측정 스크립트)에 걸린다.
- 긴 부칙 발췌(사용자 결정 2026-11-16): 누적 부칙이 길면 프롬프트에는 구역을 제목 줄째로 골라 싣는다. 기계 검사는 발췌가 아니라 원문 칸 전체에서 인용을 확인한다. 두 조건을 지킬 때만 발췌를 쓴다.
- `user-compiler2-phase2-pilot-20261117`(compiler#2 댓글 6936322052): 2단계 교차 확인은 시범 약 500건만 먼저 돌린다.
- `user-stage2-stop-20261117`(PR #7 본문의 결정 근거, LLM 시행일 판단 기록): 2단계는 시범에서 멈추고 나머지 후보는 돌리지 않는다.
- compiler 통합의 사용자 결정과 리드 재정(`lead-c2-integration-contract-20261117` 등)은 PR #7 본문의 "결정 근거" 절에 있다.

## 대상과 우선순위

판본 사본 하나마다 아래 순서로 처리한다. 앞 항목에 걸리면 뒤 항목을 보지 않는다.

1. 보호 목록 판본: LLM 판단도 교차 확인도 하지 않는다. 사본 SHA-256이 목록에 없으면 사용자 확인 대기열로 보낸다.
2. 사본 내용이 다른 판본: 날짜를 채택하지 않고 사본별 후보만 남긴다. 채택 여부는 사용자 확인 항목이다.
3. 유효한 XML 시행일자: 그 날짜를 쓴다. 교차 확인하지 않는다.
4. 원문(조문, 부칙, 제개정이유, 개정문)이 모두 빈 판본과 HTML 판본: 대상이 아니다.
5. 원장 항목이 policy(model, effort, prompt_version, runner_version)와 다르거나 원천 SHA-256이 다르면 항목이 없는 것으로 본다.
6. 파서가 정하지 못한 판본: 기계 검사를 통과한 LLM 날짜를 status `llm`으로 쓴다.
7. 파서가 XML 시행일자 없이 정한 판본: 검사를 통과한 LLM 날짜가 같으면 일치, 다르면 미해결로 돌리고 두 후보를 남긴다. LLM이 날짜를 내지 못하면 불성립으로 기록하고 파서 결과를 둔다.
8. 원장 항목이 없는 판본: 파서 결과를 둔다. 대기열에 남는다.

자기 부칙이 원천에 없는 누적 부칙 판본(compiler 이슈 9 규칙 1, [시행일 예외 문서](enforcement-date-exceptions.md)의 E-OWN-ADDENDUM)은 위 순서와 별개로 LLM 판단과 교차 확인을 적용하지 않는다. 계획 조립이 이 판본에 공포일 + 21일을 쓰고, 원장 항목이 있어도 LLM 날짜, LLM 다음 판본 확인, status `llm` 표시, 교차 확인을 모두 건너뛴다. 근거에는 `own_addendum_missing`과 `llm_not_applied`(`reason`: `own-addendum-missing`)가 남고, 대체한 종전 결과는 `replaced`에 남는다.

일부만 지목하는 단서 판본(compiler 이슈 9 규칙 2, [시행일 예외 문서](enforcement-date-exceptions.md)의 E-PROVISO-MAIN-DATE)에서는 6번의 기계 검사 가운데 단서 계열 blocking(`quote-proviso`, `section-proviso`, `proviso-after-quote`, `llm-proviso`)을 거둔다. 거두려면 판단 날짜가 단서 앞의 주된 문장 날짜로 확인되고, 단서가 판본의 일부만 지목하고, 단서가 붙은 구역이 판본의 것으로 확인되어야 한다. 다른 blocking 사유는 그대로다. 거둔 판본에도 관문과 LLM 다음 판본 확인, 교차 확인이 종전대로 걸린다. 이 단계가 날짜를 거두면 계획은 그 판본에 규칙 2를 끄고 다시 조립하므로 그 판본의 결과는 규칙 2가 없을 때와 같다. 규칙 2로 파서가 새로 날짜를 낸 판본의 판단은 판단 당시 체인과 달라 `llm_not_applied`(`chain-changed`)로 적용하지 않는다.

LLM은 기간을 계산하지 않는다. "공포 후 1개월이 경과한 날" 같은 상대기간과 부칙이 빈 판본의 기본 기간(21일, 6일)은 LLM 날짜가 되지 못한다.

## 기계 검사 계약

`tools/llm-date-judgment/checks.py`가 판단 직후에 검사하고 결과를 원장에 쓴다. 날짜가 있는 판단은 아래를 모두 통과해야 채택할 수 있다.

- 인용이 지정한 칸 원문(공백 제거)에 그대로 있다.
- 인용이 같은 줄의 인용 부호 쌍 안에 있지 않다. 낫표는 법령 제목에 쓰이므로 세지 않는다.
- 날짜 문자열이 인용 안에 있고 달력상 유효하다.
- 시행 동사가 서술어 위치에 있다. 동사 어간은 인용 안에 있고 어미는 칸 원문에서 읽는다. 종결형이나 연결형(하되, 하고, 하며, 하나, 되며, 되고, 되되)만 받고 관형형과 명사형은 받지 않는다.
- 종결형(다, 함, 됨, 킴으로 끝나는 어미)은 칸 원문에서 바로 뒤 글자가 마침표, 쉼표, 세미콜론, 닫는 부호이거나 칸 끝일 때만 받는다. 그 밖의 글자(는, 고, 면, 던, 며, 지, 니, 에, 과 등)가 오면 인용형, 연결형, 명사형 쓰임이므로 받지 않는다. 뒤에 올 수 있는 글자가 열린 집합이므로 받는 글자를 나열한다. 칸의 마지막 줄이 아닌 줄 끝은 문장 끝이 아니다. 그런 줄 끝에서 마침표 없이 끝나는 시행 문장은 채택하지 않고 미해결로 남는다.
- 공포일 날짜는 "공포한 날부터 시행" 꼴과 원천 공포일자가 맞아야 한다. 라벨 날짜는 자치법규의 유일한 부칙에서만 받는다.
- 부칙 제목이 둘 이상인 칸에서는 인용이 밝힌 제목의 구역 안에 있다. 다음 판본 공포일과 같거나 늦은 라벨의 구역은 "공포한 날"과 라벨 날짜의 근거가 되지 못한다(user-label-not-on-or-after-next-revision-20261103).

인용 문장이 적용례인지, 다른 법령의 시행 서술인지 같은 의미 판단은 검사하지 않는다. 그 정확도는 정답 표본으로 측정한다. 결과는 "LLM 판단" 표시로 사용자에게 보인다.

## 프롬프트

프롬프트 본문은 `tools/llm-date-judgment/prompts/v2.md`이고 출력 형식은 `schema/judgment.schema.json`이다. 판단 기준은 이슈에 기록된 사용자 결정과 리드 기술 재정만 옮기고 근거를 붙인다. 프롬프트 판은 시스템 문장, 프롬프트 본문, 출력 형식의 SHA-256으로 정한다(`judge.py prompt_version`).

호출은 지역 `claude -p`를 도구 없이 쓰고 사용자 설정을 읽지 않는다(`--setting-sources project`, 빈 작업 폴더). 실행 환경의 게이트웨이 변수는 그대로 물려준다. 유료 API 키는 쓰지 않는다. 실행기는 환경에 `ANTHROPIC_API_KEY`가 있으면 시작하지 않는다.

## 원장

운영 폴더 아래에 둔다.

- `ledger/<dataset>.json`: 정본. 최상위는 schema_version, dataset, policy, protected_list_sha256, entries다. 항목 키는 (dataset, identity, revision, source_sha256)이다.
- `ledger/<dataset>.journal.jsonl`: 판단마다 한 줄. compaction이 정본에 합친다.
- `ledger-history/<dataset>.jsonl`: 바뀐 항목.
- `raw/<prompt_version>/<model>/<effort>/<sha256>-<시각>-<임의값>/`: CLI 원 응답과 호출 인자. 덮어쓰지 않는다.
- `failures/<prompt_version>/<model>/<effort>/failures-<dataset>.json`: policy별 대상 실패 수. 프롬프트나 모델을 바꾸면 새로 센다. `open_streak`에는 강제 중단으로 끝나지 않은 연속 실패가 실패한 호출마다 한 줄씩 남는다. 형식이 맞지 않으면 실행기는 호출하기 전에 종료 코드 2로 끝난다. `--retry-failed`는 이 파일을 읽지 않고 비운다.
- `queue/`: 대기열 생성기의 `new-<날짜>.jsonl`, `seen.jsonl`, `pending.json`.

판단 항목은 판단, 검사 결과, 채택 여부, 날짜, 모델, effort, 프롬프트 판, 실행기 판, 판단 시각, 입력 조건, 판단 시점의 파서 결과(manifest SHA-256 포함)와 교차 확인 결과, 사용량과 표시 가격을 담는다. 실행기 판이 바뀌면 compaction이 저장된 판단을 새 검사로 다시 검사하고 교차 확인 값도 다시 정한다. 보호 판본은 사유 "사용자 결정 보호"의 제외 항목으로 남는다. 반복 실패로 건너뛴 판본은 `failed` 항목으로 남는다. 원문이 바뀌면 SHA-256이 바뀌어 대기열로 돌아간다.

## 원문의 NUL

원천 캐시의 원문에 NUL(U+0000) 바이트가 있으면 판단 도구는 NUL을 지운 바이트로 파싱한다. 캐시의 원본 바이트는 바꾸지 않는다. 이 처리는 PR #13에서 들어왔다.

- `source_text.read_source`는 NUL을 지운 바이트로 XML을 파싱한다. `judge.py`의 판단과 재검사, 측정 도구 `gold_run`과 `semantic_forms`가 이 함수로 원문을 읽는다. 이 함수가 돌려주는 `source_sha256`과 `source_bytes`는 원본 바이트로 잰다. 원장 키의 `source_sha256`도 이 값이다. 그래서 원장의 해시와 프롬프트에 넣은 문장은 다른 바이트에서 나온다. 원문이 그대로이면 같은 원장 항목을 찾는다.
- `measure/full_scan.scan`(대기열 생성기가 쓴다)은 NUL을 지운 텍스트에서 메타데이터 칸을 읽는다. 머리 길이 검사와 행의 `sha256`, `bytes`는 원본 바이트로 잰다.
- 지운 NUL이 있으면 두 함수 모두 stderr에 `warning: removed <개수> NUL character(s) from <파일 경로> before parsing` 경고를 쓴다. `read_source`는 파싱이 성공한 뒤에만 쓴다. 파싱이 실패하면 NUL을 지운 바이트의 파싱 오류로 끝난다. `scan`의 개수는 그 행이 읽은 바이트에서 센다. 시행일자가 유효한 행은 머리(머리에서 시행일자를 찾지 못했으면 파일 전체)에서, 그 밖의 행은 파일 전체에서 센다.
- 시험은 `tools/llm-date-judgment/tests/test_nul.py`에 있다.

## 실행

```sh
# 대기열 생성(원자료 머리 스캔, LLM 호출 없음). 수집 뒤 사람이 직접 실행한다.
python3 -I tools/llm-date-judgment/queue_build.py --cache <cache> --ops <ops> \
  --protected git-writer/data/llm-protected-revisions.json [--manifest <enforcement manifest>]
# 판단(사용자가 승인한 호출 수를 --max-calls로 준다)
python3 -I tools/llm-date-judgment/judge.py run --dataset ordinances --model <model> --ops <ops> \
  --cache <cache> --targets <ops>/queue/pending.json \
  --protected git-writer/data/llm-protected-revisions.json --max-calls <n>
# 모델, effort, 프롬프트를 바꿀 때만: 재판단 대상 수를 먼저 출력하고 --max-calls 안에서 부른다
#   ... --replace-policy
# 지속 실패로 건너뛴 대상을 다시 부를 때만
#   ... --retry-failed
# 시험
python3 -m unittest discover tools/llm-date-judgment/tests
```

대기열은 일일 수집에 연결하지 않는다(사용자 결정 Q4). 수집이 끝난 뒤 위 명령으로 직접 만든다. 대기열 생성기는 자기 잠금(`queue/lock`)만 잡고, 다른 생성기가 잡고 있으면 기다리지 않고 건너뛴다. 실행기의 운영 잠금은 잡지 않으므로 판단 중에도 만들 수 있다. 생성기는 처음 본 키를 `new-<날짜>.jsonl`에 적고, 바이트가 같은 사본은 대상 하나로 묶으며(`other_paths`), 원자료에서 더 찾지 못한 원장 항목 수(`stale_entries`)를 보고한다.

실행기는 운영 폴더의 잠금을 잡고 대상을 순서대로 하나씩 부른다. 원장 policy와 다른 모델, effort, 프롬프트로 실행하면 `--replace-policy` 없이 거부한다. 판단 없음이 연속 5번이면 멈추고 마지막 오류 요약과 그 다섯 키(`stop_keys`)를 보고한다. 직전 멈춤과 다른 키 묶음에서 멈추면 공통 원인(사용 한도, 로그인)으로 보아 그 실패를 대상별 실패 수에서 뺀다. 직전 멈춤과 같은 키 묶음에서 다시 멈추면 뺀 실패까지 다시 센다. 그래서 세 번째 같은 멈춤 뒤에는 그 대상들을 건너뛴다(lead-compiler2-a2-a3-20261117). 3번 실패한 대상은 건너뛰고 보고에 수와 키를 적는다. 원장에는 날짜 없이 `kind: failed`, 사유 "지속 실패", 실패 횟수, 마지막 오류 요약으로 남고, compiler는 파서 결과나 미해결을 그대로 둔다. `--retry-failed`를 주면 실행 시작 때 그 policy의 실패 기록을 비우고 다시 부른다. 모델, effort, 프롬프트를 바꿔도 새로 센다. 재시도 뒤 다시 건너뛴 대상의 `failed` 항목은 새 실패 횟수와 오류로 바뀐다. 원천 파일이 없거나 바뀐 대상도 건너뛰고 키를 적는다. 원 응답만 있고 원장 항목이 없는 키는 같은 모델, effort, 프롬프트 판의 원 응답에서 항목을 복원한다. 실행기 판은 보지 않고 현재 검사를 다시 한다. 복원 항목의 입력 조건(다음 판본 공포일, 파서 결과)은 호출 때의 값이다. `one`과 측정 스크립트를 포함해 모든 호출은 `ANTHROPIC_API_KEY`가 있으면 거부된다.

## OpenAI 호환 API

`one`과 `run`의 기본 backend는 `claude`이며 기존 CLI 호출과 원장 형식을 유지한다. `--backend openai`를 주면 Chat Completions API를 호출한다. 실제 API 호출과 과금 승인은 구현 승인과 별개다. 시험은 가짜 서버와 가짜 키만 사용한다.

```sh
python3 -I tools/llm-date-judgment/judge.py one --dataset admrules --source <source.xml> \
  --model <model> --workdir <empty-folder> --backend openai --base-url <base-url> \
  --api-key-env <key-variable> --timeout 900
```

base URL은 `/v1` 같은 API 접두사까지 받으며 실행기가 `/chat/completions`를 붙인다. HTTP와 HTTPS를 받는다. 인증 정보, query와 fragment가 든 URL은 거부한다. 키는 지정한 환경 변수에서만 읽으며 기본 이름은 `OPENAI_API_KEY`다. 키에는 공백 없는 visible ASCII 문자만 허용한다. `ANTHROPIC_API_KEY`가 존재하면 두 backend 모두 거부한다. 이 규칙은 다른 환경 변수의 키가 무료임을 보장하지 않는다.

기본 응답 형식은 `--response-format json_schema`다. 서버가 이를 지원하지 않으면 사용자가 `--response-format json_object`를 명시한다. 실행기는 자동으로 형식을 바꾸거나 재시도하지 않는다. redirect와 환경 proxy도 사용하지 않는다. API backend는 기본 effort만 받는다. 두 backend는 같은 시스템 문구, 프롬프트, 스키마와 기계 검사를 사용한다. API 응답은 중첩 값까지 스키마를 검사한다. 지원하지 않는 스키마 keyword도 거부한다.

API 정책과 판단 또는 실패 항목에는 `backend: openai`, 최종 endpoint의 `endpoint_sha256`, `response_format`을 추가한다. 기존 CLI 정책에는 이 필드들이 없다. endpoint, backend, model 또는 응답 형식이 달라지면 `--replace-policy`가 필요하다. 양쪽 정책의 필드 부재도 비교하므로 서로의 판단을 채택하지 않는다. API raw와 failures 경로는 `openai/<endpoint_sha256>/<response_format>/<prompt_version>/<model_sha256>/<effort>`를 사용한다. 이전 정책의 실패 수와 raw 복구를 섞지 않는다.

실행기는 URL, 키와 키 환경 변수 이름을 기록하지 않는다. 성공 응답도 이 문자열을 반사하면 거부한다. 공백 정규화 전후에 검사한다. 실패 응답은 본문이나 예외 대신 고정 오류 분류만 남긴다. API 사용량은 `prompt_tokens`, `completion_tokens`, `total_tokens`의 음수가 아닌 정수만 남기며 가격을 계산하지 않는다. `gold_run`과 `estimate`는 CLI 전용이다. `gold_run run`은 남은 API 결과를 보존한 뒤 CLI로 다시 호출하며 `score`와 `estimate`는 API 전용 표본과 혼합 표본을 거부한다.

## 사용자 결정 보호 목록

정본은 `git-writer/data/llm-protected-revisions.json`이다. 결정 기록(compiler#1 이슈 본문과 댓글 전량, compiler#2 본문, 시행일 예외 문서)에서 판본 번호를 기계적으로 뽑고 분류해 만들었다(`tools/llm-date-judgment/measure/protect_candidates.py`, `protect_classify.py`). 보호 기준은 다음과 같다.

- 승인 등록표의 판본이다.
- 사용자 결정 기록이 판본을 지목하고 결과를 적은 판본이다. 결정 질문의 예시가 고른 안 아래에서 결과를 하나로 정하는 판본도 든다.
- 예외 문서가 같은 문장에서 결과를 사용자 결정 id에 귀속한 판본이다. 리드 확인이 필요하다.

데이터 파일의 `record_result`는 결정 기록이 적은 결과 문자열이고, `expected`는 compiler#1 r25c 파서 결과(기록에서 온 509050과 2120871은 그 기록)에서 옮긴 기대값이며 출처는 `expected_source`에 있다. compiler 통합 때 이 필드들을 알려진 필드로 등록한다.

판본을 지목해 미해결로 둔 판본은 보호하지 않는다. 사용자가 판본을 지목해 새로 결정하면 이 표와 데이터 파일에 함께 더한다. 시험이 두 목록의 일치를 확인한다.

<!-- protected-revisions:start -->
| 판본 | 데이터셋 | 기록이 정한 결과 | 결정 id | 근거 |
|---|---|---|---|---|
| 2200000088451 | admrules | 20090627 | user-amendment-explicit-dates-20261113 | approval registry; user-amendment-explicit-dates-20261113 (comment 6841451678) |
| 2200000097543 | admrules | 19950825 | id 없음(2026-10-26 사용자 선택 "부칙처럼 해석") | issue body item: user selection (2026-10-26) "부칙처럼 해석" names this example and its sentence 본 지침은 1995년 8월 25일부터 시행한다 fixes one date under the chosen option |
| 2200000104677 | admrules | 19981007 | user-amendment-explicit-dates-20261113 | approval registry; user-amendment-explicit-dates-20261113 (comment 6841451678) |
| 496220 | ordinances | 19990101 (valid source effective date, replayed on it) | id 없음(2026-10-26 사용자 선택 "시행일로 재생, 정렬은 다음 키로") | issue body item: example of the broken promulgation date question; user selection "시행일로 재생, 정렬은 다음 키로" fixes the result |
| 509050 | ordinances | enactment, not repeal | user-repeal-and-enact-as-enactment-20261103 | comment 6620840356 user decision 3 names the result (repeal-and-enact with articles is an enactment) |
| 806099 | ordinances | 20080321 | single-label-date-priority-20261103 | comment 6593104875 (user decision lists the result) |
| 847263 | ordinances | 20060628 | single-label-date-priority-20261103 | comment 6593104875 (user decision lists the result) |
| 873698 | ordinances | 19990101 | user-explicit-date-kept-20261104 | user-explicit-date-kept-20261104 (comment 6623245364), comments 6624108041 and 6731875583 |
| 879919 | ordinances | keep current behaviour (21-day default) | user-879919-twenty-day-kept-20261104 | user-879919-twenty-day-kept-20261104 (comment 6624108041 item 5) |
| 931559 | ordinances | promulgation day (body clause first) | id 없음(2026-10-26 사용자 선택 "본문 시행 문구 우선") | issue body item: the chosen option "본문 시행 문구 우선" gives the promulgation day for this example |
| 1000238 | ordinances | 20071201 | id 없음(2026-10-27 사용자 결정, 댓글 6437632923) | approval registry; comment 6437632923 (user decision, one-month calculation) |
| 1006223 | ordinances | 20020821 | single-label-date-priority-20261103(2026-10-27 사용자 정정 포함) | comment 6437566094 (2026-10-27 user correction), comment 6593104875 (user decision lists the result) |
| 1011016 | ordinances | 20110101 | id 없음(2026-10-26 사용자 선택 "적힌 날짜 그대로", compiler#1 본문) | approval registry; issue body (explicit date earlier than promulgation kept as written), comment 6571062276 |
| 1018380 | ordinances | 20100101 | user-explicit-date-kept-20261104 | user-explicit-date-kept-20261104 (comment 6623245364 names the result that the chosen option keeps) |
| 1025947 | ordinances | 20110101 | user-proviso-scope-enforcement-sentence-20261103 | enforcement-date-exceptions.md E-CASES: the sentence gives 2011-01-01 and names user-proviso-scope-enforcement-sentence-20261103 |
| 1063983 | ordinances | 20070601 | user-1063983-explicit-clause-date-20261113 | approval registry; user-1063983-explicit-clause-date-20261113 (comment 6841521863) |
| 1079521 | ordinances | 19991231 | id 없음(2026-10-27 사용자 확인, 댓글 6437602564) | comment 6437602564 (2026-10-27 user confirmation), comment 6571062276 |
| 1081693 | ordinances | 20141021 | id 없음(2026-10-27 사용자 확인, 댓글 6437602564) | comment 6437602564 (2026-10-27 user confirmation), comment 6571062276 |
| 2113963 | ordinances | 19960701 | user-explicit-date-without-buteo-20261104 | user-explicit-date-without-buteo-20261104 (comment 6730055022 names the result) |
| 2120871 | ordinances | repealed from 2026-04-10 | user-repeal-and-enact-repeal-only-is-repeal-20261103 | comment 6620840356 user decision 3 names the result (user-repeal-and-enact-repeal-only-is-repeal-20261103) |
<!-- protected-revisions:end -->

## 정확도 (2026-11-16 측정, 기준값 아님)

정답 표본 90건은 사용자 결정과 리드 기록이 결과를 정한 판본이며 LLM 호출 전에 고정했다. 모델별로 한 번씩 판단했다. 측정 판은 프롬프트 `p2-706ea70aa0896c60`, 측정용 실행기 proto-2다. 저장된 판단을 실행기 r2의 검사로 다시 채점해도 아래 수는 같다.

날짜 결과 80건(등급 A, B, B2):

| 모델 | 정답 일치 | 잘못 채택 | 채택 안 함(판정 보류 또는 검사 탈락) |
|---|---|---|---|
| Opus 5.5 | 79 | 1 | 0 |
| Sonnet 5.5 | 79 | 1 | 0 |
| Haiku 5.5 | 74 | 3 | 3 |

구조 결과 10건(등급 S, 단서 찾기): Opus 10, Sonnet 10, Haiku 9.

Opus와 Sonnet의 잘못 채택 1건(2200000095587)은 자기 부칙이 없는 일부개정 판본에서 이전 판본 부칙의 날짜를 채택한 경우다. 기계 검사로 막지 못하는 알려진 한계이며 후속 과제다(stale-addendum-attribution). Haiku의 잘못 채택은 1017994, 819124, 2200000095587이다. 재현 명령은 `tools/llm-date-judgment/measure/gold_run.py`(`run`, `score`)에 있다.

## 강제 중단과 재개

실행기가 강제로 중단되어도 다음 실행이 이어서 처리한다. 저장 순서와 재개 결과는 아래와 같다. 시험은 `tools/llm-date-judgment/tests/test_resume.py`에 있다.

- 호출마다 raw 폴더에 `prompt.txt`, `stdout.json`, `stderr.txt`를 쓴 뒤 응답을 읽는다. 성공이면 열린 연속 실패를 비워 실패 기록에 저장하고, `call-args.json`을 쓰고, 원장 journal에 더한다. 실패면 `call-args.json`을 쓰고 실패 수를 저장한다.
- 실패 수를 저장하기 전에 중단된 호출은 세지 않는다. 다음 실행이 그 대상을 다시 부른다.
- 성공한 호출의 `call-args.json`까지 쓰고 중단되면 다음 실행은 새로 부르지 않고 raw 응답에서 항목을 복원한다.
- 강제 중단은 연속 실패를 끝내지 않는다. 다음 실행은 `open_streak`를 이어받는다. 정상 종료(대상 소진, `--max-calls`, 연속 실패 정지)는 연속 실패를 닫는다. 이어받은 연속 실패에는 같은 대상이 두 번 들어갈 수 있으므로 정지 판정은 서로 다른 대상 수로 하고, 감면은 실패한 호출마다 하나씩 되돌린다.
- raw의 `stdout.json`이나 `call-args.json`이 JSON 객체가 아니거나, `call-args.json`에서 복원에 쓰는 칸의 형식이 다르면 그 폴더는 복원하지 않는다. 같은 형식의 실시간 응답은 고정 문구의 실패로 센다. 응답의 `usage`가 객체가 아니거나 `total_cost_usd`가 수가 아니면 그 칸만 비우고 판단은 쓴다. 오류 요약에는 응답의 `result` 원문을 문자열일 때만 200자까지 넣고, 다른 형식이면 고정 문구를 넣는다.
- 측정 도구 `measure/gold_run.py`는 저장된 `entry.json`이 지금 프롬프트로 같은 원문 바이트(SHA-256)를 판단한 성공 결과일 때만 재사용한다. 그 밖의 결과와 읽지 못하는 파일은 `<사례>.abandoned/<번호>`로 옮긴 뒤 새로 부른다. `score`도 성공 판단의 원문 SHA-256을 대조한다. 다르면 표본을 다시 실행하라는 오류로 중단하고 기존 `score.json`과 `score.md`를 보존한다.

## 알려진 한계

- 이전 판본 부칙 승계: 부칙 제목이 하나뿐인 칸에서는 인용한 명시 날짜가 이전 판본의 것인지 검사가 가리지 못한다(시험 `test_known_limit_previous_revision_addendum`).
- 칸의 마지막 줄이 아닌 줄 끝에서 마침표 없이 끝나는 시행 문장은 채택하지 않는다. 운영 보고에서 건수를 센다.
- 연결 어미 뒤의 이어짐("-고 나서", "-고도", "-고는")은 검사가 막지 않는다. 운영 보고에서 건수를 센다.
- 인용 깊이는 줄마다 센다. 열린 채 끝나는 줄과 짝 없는 닫는 부호가 있는 줄은 줄 전체를 인용으로 보지만, 세 줄 이상에 걸친 인용의 가운데 줄은 인용으로 보지 않는다. 전각 따옴표는 세지 않는다. 실데이터 건수를 따로 잰다.

## 표시

LLM이 정한 날짜는 date index의 status `llm`, frontmatter의 `날짜판단상태: "llm"`과 `시행일근거문장`, 커밋 제목의 " (LLM 판단)"으로 파서 결과와 구별된다. compiler 통합(PR #7)이 이 표시를 구현했고, `--llm-ledger`를 준 시행일 모드 빌드에만 나타난다. 옵션과 교차 확인 불일치의 처리는 README의 날짜 기준 옵션 절에 있다. cli-tools는 epruseal/cli-tools#2를 구현한 epruseal/cli-tools PR 5에서 "LLM 판단"과 근거 문장, 교차 확인 불일치를 보인다.

## 사용자 확인 항목

- 사본 내용이 다른 판본의 날짜 채택 여부(사용자 결정: 채택하지 않고 후보만 남긴다).
- 2단계 교차 확인의 실행 범위(사용자 결정: 시범 약 500건만 돌리고 시범에서 멈춘다, `user-compiler2-phase2-pilot-20261117`, `user-stage2-stop-20261117`).
