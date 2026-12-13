"""Exercise the existing Python ABI against a loopback-only HTTP fixture."""
import json
import sqlite3
import unittest

from app.agent_client import complete
from app.agent_settings import active_config, agent_setting_read, agent_setting_save
from tests.agent_gateway_fixture import gateway


class Channels(unittest.TestCase):
    def test_isolation(self):
        db = sqlite3.connect(':memory:')
        self.addCleanup(db.close)
        db.execute('CREATE TABLE plan_fill_settings(id INTEGER PRIMARY KEY,provider,url,token,agent)')
        db.execute("INSERT INTO plan_fill_settings VALUES(1,'openclaw','http://gateway','fixture-a','main')")
        for service, model in [('openai','gpt-4.1-mini'), ('deepseek','deepseek-flash'),
                               ('hermes','hermes-agent'), ('claude','claude-sonnet-4-6')]:
            url = 'http://hermes:8642/v1' if service == 'hermes' else ''
            agent_setting_save(db, service, url, model, 'fixture-'+service)
            self.assertEqual(active_config(db)[2], 'fixture-'+service)
        agent_setting_save(db,'openclaw','http://gateway','main','')
        self.assertEqual(active_config(db)[2], 'fixture-a')
        agent_setting_save(db,'openai','','gpt-4.1','')
        self.assertEqual(active_config(db)[2], 'fixture-openai')
        self.assertNotIn('fixture-',json.dumps(agent_setting_read(db)))

    def test_protocols(self):
        with gateway() as server:
            for protocol, model, path in [('chat','org/model:free','/v1/chat/completions'),
                                          ('messages','claude-sonnet-4-6','/v1/messages'),
                                          ('openclaw','main','/v1/chat/completions')]:
                anthropic = protocol == 'messages'
                reply = ({'stop_reason':'end_turn','content':[{'type':'text','text':'ok'}]}
                         if anthropic else {'choices':[{'message':{'content':'ok'}}]})
                server.reply = 200, {}, json.dumps(reply).encode()
                self.assertEqual(complete(server.url+'/v1','fixture',model,'prompt',{'a':1},protocol), 'ok')
                actual, headers, body = server.received[-1]
                self.assertEqual(path,actual)
                payload = json.loads(body)
                self.assertEqual(payload['model'],'openclaw/main' if protocol=='openclaw' else model)
                if anthropic:
                    self.assertEqual(headers['x-api-key'],'fixture')
                    self.assertNotIn('Authorization',headers)
                    self.assertEqual(payload['system'],'prompt')
                    self.assertEqual(payload['messages'][0]['role'],'user')
                else:
                    self.assertEqual(headers['Authorization'],'Bearer fixture')
                    self.assertEqual('tool_choice' in payload,protocol=='openclaw')


if __name__ == '__main__':
    unittest.main()
