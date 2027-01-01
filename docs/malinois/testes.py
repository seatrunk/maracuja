"""Casos de conformidade independentes de credenciais, relógio, rede ou repositórios."""
from copy import deepcopy
from validar import (ROOT, VALIDATOR, ValidationError, decode, load, validate, validate_pair,
                     validate_receipt, validate_human_choice)


def run():
    ex = {int(p.name[:2]): load(p) for p in (ROOT / 'exemplos').glob('*.json')}
    if set(ex) != set(range(1, 16)):
        raise ValueError("inventário dos exemplos inesperado")
    for x in ex.values():
        validate(x)
    options = {'dec-16': {'keep', 'change'}}
    pairs = [(1, 2), (3, 4), (5, 6), (9, 10), (11, 12), (13, 14)]
    for a, b in pairs:
        validate_pair(ex[a], ex[b], options)
    matrix = {('C1', 'linux-amd64'), ('C1', 'windows-amd64')}
    def receipt(x, required=matrix):
        validate_receipt(ex[1], x, required)
    for n in (6, 10, 12):
        receipt(ex[n])
    def human(x, **overrides):
        ctx = dict(human=True, authorized=True, fresh_snapshot=True, card_version=7)
        validate_human_choice(x, ex[4], **{**ctx, **overrides})
    human(ex[5])

    def change(n, path, value=None, remove=False):
        x = deepcopy(ex[n])
        parts = [int(k) if k.isdecimal() else k for k in path.split('.')]
        y = x
        for key in parts[:-1]:
            y = y[key]
        if remove:
            del y[parts[-1]]
        else:
            y[parts[-1]] = value
        return x
    validate(change(1, 'payload.cardVersion', 0))
    validate(change(1, 'requestId', 'r' * 96))
    validate(change(2, 'payload.observedAt', '2028-02-29T04:23:02.321Z'))
    validate(change(7, 'payload', {'code': 'forbidden', 'retry': 'never'}))

    negatives = []
    def reject(label, func, *args, **kwargs):
        try:
            func(*args, **kwargs)
        except (ValidationError, ValueError):
            negatives.append(label)
        else:
            raise ValueError('aceitou caso inválido: ' + label)

    bad = [
        (1,'protocolVersion','2.0'),(1,'requestId','x'*97),(1,'payload.execute',True),
        (1,'intentRevision',0),(1,'payload.cardVersion',-1),(1,'payload.actor','other'),
        (3,'payload.requestedMode','build'),(4,'payload.observedAt','never'),
        (4,'payload.state','running'),(5,'payload.expectedStateVersion',0),
        (6,'payload.state','completed'),(6,'payload.receipt.git.candidateSha','123'),
        (6,'payload.receipt.git.integration','not_integrated'),(6,'payload.receipt.git.privatePath','/private'),
        (6,'payload.receipt.receiptVersion',0),(6,'payload.cost.usdMicros',0),
        (7,'payload.retry','execute'),(8,'payload.nextActions',['answer']),
        (8,'payload.nextActions',['review_delivery']),(8,'payload.cost.usdMicros',0),
        (1,'projectId','022'),(1,'projectId','0'),(1,'projectId',22),(1,'cardId','card-71'),
        (1,'intentId','id\n'),(1,'requestId','req-a\n'),(1,'projectId','22\n'),(1,'cardId','MAR-71\n'),
        (4,'payload.decision.id','dec-16\n'),(6,'payload.receipt.git.baseSha','a'*40+'\n'),
        (7,'payload',{'code':'forbidden','retry':'backoff'}),(7,'payload.retry','never'),
        (2,'payload.observedAt','nao-e-dataZ'),(2,'payload.observedAt','2026-03-01T10:00:00+02:00'),
        (12,'payload.receipt.criteria.1.result','pending'),(12,'payload.receipt.gaps',['falta prova']),
        (5,'payload.human',True),(4,'payload.observedAt','2026-03-31T12:55:03Z\n')]
    for n,path,value in bad:
        reject(path, VALIDATOR.validate, change(n,path,value))
    for n,path in [(6,'payload.attemptId'),(12,'payload.receipt'),(12,'payload.receipt.criteria.0.evidenceRef')]:
        reject(path, VALIDATOR.validate, change(n,path,remove=True))
    structure = len(negatives)
    for n,path,value in [
        (1,'projectId','9223372036854775808'),(2,'payload.observedAt','2026-02-29T03:04:05Z'),
        (4,'payload.decision.options.1.id','keep'),(4,'payload.decision.recommendedOptionId','invalid'),
        (4,'payload.currentIntentRevision',4),(15,'payload.currentIntentRevision',3),
        (6,'payload.receipt.criteria.1.environment','linux-amd64'),(10,'payload.answer.decisionId','dec-17'),
        (1,'payload.decisions',[ex[1]['payload']['decisions'][0],{'id':'dec-15','summary':'Outra','originRef':'ref-2'}])]:
        reject(path,validate,change(n,path,value))
    reject('duplicada',decode,'{"id":"a","id":"b"}')
    reject('opção errada',validate_pair,ex[5],change(6,'payload.answer.optionId','change'),options)
    reject('decisão errada',validate_pair,ex[9],change(10,'payload.answer.decisionId','dec-19'),options)
    reject('confirmação ausente',validate_pair,ex[9],change(10,'payload.answer',remove=True),options)
    reject('correlação',validate_pair,ex[1],change(2,'requestId','other'))
    reject('outro cartão',validate_pair,ex[1],change(2,'cardId','MAR-72'))
    reject('opção órfã',validate_pair,ex[9],change(10,'payload.answer.optionId','other'),options)
    reject('matriz ausente',receipt,ex[12],None)
    reject('critério adicional',receipt,change(12,'payload.receipt.criteria.1.id','C2'))
    reject('prova ausente',receipt,change(12,'payload.receipt.criteria.1',remove=True))
    reject('critério ausente',validate_receipt,change(1,'payload.success',['x','y']),ex[12],matrix|{('C2','linux-amd64')})
    for key in ['human','authorized','fresh_snapshot']:
        reject(key,human,ex[5],**{key:False})
    reject('cartão alterado',human,ex[5],card_version=8)
    reject('estado alterado',human,change(5,'payload.expectedStateVersion',1))
    reject('opção ausente',human,change(5,'payload.optionId','x'))
    print(f'OK · {len(ex)} exemplos, {len(pairs)} pares, 3 recibos e uma escolha humana simulada')
    print(f'OK · {len(negatives)} rejeições esperadas ({structure} de esquema e {len(negatives)-structure} adicionais)')


if __name__ == '__main__':
    run()
