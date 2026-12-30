"""Rehearse delivery across 20 synthetic pairs. Does not measure human outcomes."""
import json

from api import Workspace


def rehearse(team, count):
    w = Workspace()
    try:
        w.setUp()
        writer = w.register("writer", platform="Claude Code")
        reader = w.register("reader", platform="Codex")
        chat = w.register("chat", board=False)
        cases = []
        w.req("projects", dict(action="shareDecisions", enabled=False))
        for index in range(count):
            # Each pair has a distinct, pre-existing rule. A second agent takes both tasks.
            area = f"Formulário {index + 1}"
            origin = w.command("create", text=f"Ajustar foco em {area}", area=area)["id"]
            w.command("delegate", id=origin, version=0, agent="@writer")
            source, = w.tool(writer, "wakeup")["mentions"]
            w.tool(writer, "ack", message=source["id"], requestId="ack-"+origin)
            w.tool(writer, "submit", id=origin, version=1, requestId=origin, text="Versão inicial")
            rule = f"Manter o foco no campo {team}-{index + 1}."
            w.command("revise", id=origin, version=2, text="Anotação só da origem",
                      decision=dict(area=area, rule=rule, reason="Evitar redigitação."))
            cases.append((area, origin, rule))

        for enabled, label in [(False, "antes"), (True, "depois")]:
            if enabled:
                w.req("projects", dict(action="shareDecisions", enabled=True))
            w.assertEqual(w.req()["project"]["shareDecisions"], enabled)
            for area, origin, rule in cases:
                task = w.command("create", text=f"Exibir prazo em {area} ({label})", area=area)["id"]
                w.command("delegate", id=task, version=0, agent="@reader")
                mention, = w.tool(reader, "wakeup")["mentions"]
                w.assertEqual(mention["task"], task)
                w.tool(reader, "ack", message=mention["id"], requestId="ack-"+task)
                card, = w.tool(reader, "tasks", id=task)["tasks"]
                w.assertEqual(mention["decisions"], card["decisions"])
                w.assertEqual([(d["task"], d["version"], d["rule"]) for d in card["decisions"]],
                              [(origin, 1, rule)] if enabled else [])
                w.assertNotIn("Anotação só da origem", str([mention, card]))
                w.tool(reader, "submit", id=task, version=1, requestId=task, text="Prazo visível")
                w.command("approve", id=task, version=2)
            w.assertEqual(len(w.req()["decisions"]), count)
            w.command("message", text="@chat conferir mensagens")
            w.assertNotIn("Manter o foco", str(w.tool(chat, "wakeup")))
        rows = w.req("attempts")["items"]
        w.assertEqual(len(rows), 3 * count)
        w.assertEqual(sum(r["sharingAtStart"] for r in rows), count)
        w.assertEqual(sum(r["result"] == "accepted" for r in rows), 2 * count)
        w.assertTrue(all(r["costUsd"] is None for r in rows))
        return count
    finally:
        w.doCleanups()


if __name__ == "__main__":
    teams = [rehearse(i, count) for i, count in enumerate([7, 7, 6], start=1)]
    print(json.dumps(dict(synthetic=True, pairs_by_team=teams, pairs=sum(teams),
                          deliveries_checked=2 * sum(teams), human_results=None)))
