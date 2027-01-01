"""Verificação offline de mensagens e vínculos. Não executa operações de produto."""
import json
from datetime import datetime
from pathlib import Path
from jsonschema import Draft202012Validator, FormatChecker
from jsonschema.exceptions import ValidationError

ROOT = Path(__file__).resolve().parent
HEAD = ("projectId", "cardId", "intentId", "intentRevision")
KINDS = {"build": "code", "plan": "plan", "investigate": "study"}


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def unique(v, reason):
    require(len(v) == len(set(v)), reason)


def pairs(items):
    result = dict(items)
    require(len(result) == len(items), "chave JSON duplicada")
    return result


def nonfinite(value):
    raise ValueError("número não JSON: " + value)


def decode(text):
    return json.loads(text, object_pairs_hook=pairs, parse_constant=nonfinite)


def load(path):
    return decode(path.read_text(encoding="utf-8"))


SCHEMA = load(ROOT / "maracuja-malinois.schema.json")
Draft202012Validator.check_schema(SCHEMA)
VALIDATOR = Draft202012Validator(SCHEMA, format_checker=FormatChecker())


def validate(message):
    VALIDATOR.validate(message)
    require(int(message["projectId"]) <= 9223372036854775807, "projeto fora do intervalo")
    data = message["payload"]
    kind = message["type"]
    if kind == "mission.submit":
        unique([d["id"] for d in data["decisions"]], "decisão de origem duplicada")
    if kind != "mission.status":
        return
    # A disponibilidade de format:date-time depende dos extras do validador.
    datetime.fromisoformat(data["observedAt"][:-1] + "+00:00")
    requested = message["intentRevision"]
    current = data["currentIntentRevision"]
    require(current >= requested, "revisão futura")
    require((requested < current) == (data["state"] == "superseded"), "revisão obsoleta ativa")
    if "decision" in data:
        question = data["decision"]
        ids = [option["id"] for option in question["options"]]
        unique(ids, "ID de opção repetido")
        require(question["recommendedOptionId"] in ids, "recomendação inexistente")
        require(data.get("answer", {}).get("decisionId") != question["id"], "decisão aberta e encerrada")
    if "receipt" in data:
        checks = data["receipt"]["criteria"]
        unique([(item["id"], item["environment"]) for item in checks], "prova repetida")


def same_revision(a, b):
    require(all(a[k] == b[k] for k in HEAD), "missão ou revisão divergente")


def validate_receipt(submit, status, required_checks):
    """required_checks vem do plano autorizado, nunca da resposta avaliada."""
    validate(submit)
    validate(status)
    require(submit["type"] == "mission.submit" and status["type"] == "mission.status", "tipos")
    same_revision(submit, status)
    data = status["payload"]
    require("receipt" in data, "recibo ausente")
    criteria = data["receipt"]["criteria"]
    expected = {"C" + str(i + 1) for i in range(len(submit["payload"]["success"]))}
    actual = {(c["id"], c["environment"]) for c in criteria}
    require({c[0] for c in actual} <= expected, "critério desconhecido")
    if data["state"] == "completed":
        require(data["receipt"]["kind"] == KINDS[submit["payload"]["requestedMode"]], "resultado incompatível")
        require(required_checks is not None, "matriz de provas desconhecida")
        require({k for k, _ in required_checks} == expected, "matriz incompleta")
        require(set(required_checks) <= actual, "ambiente ou critério obrigatório ausente")
        require({c[0] for c in actual} == expected, "cobertura incompleta")


def validate_pair(request, response, known_options=None):
    """known_options é o registro local de opções da revisão, não fornecido pelo cliente."""
    validate(request)
    validate(response)
    require(request["type"] in ("mission.submit", "mission.get", "decision.answer"), "pedido inválido")
    require(response["type"] in ("mission.status", "error"), "resposta inválida")
    same_revision(request, response)
    require(request["requestId"] == response["requestId"], "correlação divergente")
    if response["type"] == "error":
        return
    r, s = request["payload"], response["payload"]
    answer = s.get("answer")
    decision = r.get("decisionId")
    if request["type"] == "decision.answer":
        require(answer == {"decisionId": decision, "optionId": r["optionId"]}, "opção não confirmada")
        require(s["stateVersion"] > r["expectedStateVersion"], "estado não avançou")
    if answer:
        require(decision == answer["decisionId"], "confirmação sem pedido correspondente")
        require(known_options is not None and answer["optionId"] in known_options.get(decision, ()),
                "opção não pertence à pergunta original")
    elif decision:
        require(s.get("decision", {}).get("id") == decision, "pergunta consultada ausente")


def validate_human_choice(answer, question, *, human, authorized, fresh_snapshot, card_version):
    """Pré-condições simuladas no ensaio. Em produção usar fontes autenticadas independentes."""
    validate(answer)
    validate(question)
    same_revision(answer, question)
    require(human and authorized and fresh_snapshot, "ator ou contexto inelegível")
    require(answer["type"] == "decision.answer" and question["type"] == "mission.status", "tipos")
    a, q = answer["payload"], question["payload"]
    require(q["state"] == "awaiting_decision" and "answer" in q["nextActions"], "sem decisão aberta ao ator")
    require(a["expectedStateVersion"] == q["stateVersion"] and a["cardVersion"] == card_version, "versão vencida")
    require(a["decisionId"] == q["decision"]["id"], "pergunta divergente")
    require(a["optionId"] in [v["id"] for v in q["decision"]["options"]], "opção inexistente")


if __name__ == "__main__":
    import sys
    if len(sys.argv) > 1:
        for path in sys.argv[1:]:
            validate(load(Path(path)))
            print("OK (mensagem individual)", path)
    else:
        from testes import run
        run()
