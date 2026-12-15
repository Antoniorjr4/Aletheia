"""O corpo enviado ao provedor leva as propriedades do esquema na ordem da declaração (`required`),
não em ordem alfabética. Mesmo caso e mesmo texto esperado de `ath_grammar::schema::tests`."""

import json
import unittest

from aletheia_runtime.canon import dumps, wire_dumps

CASE = {
    "messages": [{"role": "user", "content": "properties: {b, a}"}],
    "response_format": {"json_schema": {"schema": {
        "type": "object", "additionalProperties": False, "required": ["value"],
        "properties": {"value": {"anyOf": [
            {"type": "object", "additionalProperties": False, "required": ["kind", "writes", "answer"],
             "properties": {"answer": {"type": "string"}, "kind": {"type": "string", "enum": ["Plan"]},
                            "writes": {"type": "array", "items": {
                                "type": "object", "additionalProperties": False,
                                "required": ["kind", "id", "amount"],
                                "properties": {"amount": {"type": "string"}, "id": {"type": "integer"},
                                               "kind": {"type": "string", "enum": ["Update"]}}}}}},
            {"type": "object", "properties": {"z": {"type": "boolean"}, "a": {"type": "boolean"}}},
        ]}},
    }}},
}
EXPECTED = (
    '{"messages":[{"content":"properties: {b, a}","role":"user"}],"response_format":{"json_schema":{"schema":'
    '{"additionalProperties":false,"properties":{"value":{"anyOf":[{"additionalProperties":false,"properties":'
    '{"kind":{"enum":["Plan"],"type":"string"},"writes":{"items":{"additionalProperties":false,"properties":'
    '{"kind":{"enum":["Update"],"type":"string"},"id":{"type":"integer"},"amount":{"type":"string"}},'
    '"required":["kind","id","amount"],"type":"object"},"type":"array"},"answer":{"type":"string"}},'
    '"required":["kind","writes","answer"],"type":"object"},{"properties":{"a":{"type":"boolean"},'
    '"z":{"type":"boolean"}},"type":"object"}]}},"required":["value"],"type":"object"}}}}'
)


class Wire(unittest.TestCase):
    def test_propriedades_na_ordem_do_required(self):
        self.assertEqual(wire_dumps(CASE), EXPECTED)

    def test_mesmo_documento_json(self):
        self.assertEqual(json.loads(wire_dumps(CASE)), CASE)
        self.assertEqual(dumps(json.loads(wire_dumps(CASE))), dumps(CASE))

    def test_sem_required_fica_como_dumps(self):
        v = {"properties": {"b": 1, "a": 2}, "x": [1.5, None, True, "é"]}
        self.assertEqual(wire_dumps(v), dumps(v))


if __name__ == "__main__":
    unittest.main()
