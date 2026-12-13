"""Shared AI provider configuration. The original storage is retained for existing installations."""
from typing import Literal

from pydantic import Field, SecretStr
from nasmarket_scan_native import (
    agent_active_config as active_config, agent_server_config as server_config,
    agent_setting_read, agent_setting_save,
)

from .ledger import Input, transaction


class ProviderSetting(Input):
    provider: Literal['server','local','openclaw','hermes','openai_agents','openwebui','agents','openai','deepseek','gemini','qwen','qwen_intl','minimax','minimax_intl','compatible','claude','messages']
    url: str = Field(default='', max_length=2000)
    agent: str = Field(default='', pattern=r'^[A-Za-z0-9_./:-]{0,80}$')
    token: SecretStr | None = Field(default=None, max_length=8192)


def install(app, connect_db):
    path = '/api/trade/agent-settings'

    @app.get('/api/trade/plan-agent', include_in_schema=False)
    @app.get(path, summary='读取全局 AI 助手配置')
    def read():
        with transaction(connect_db) as db:
            return agent_setting_read(db)

    @app.put('/api/trade/plan-agent', include_in_schema=False)
    @app.put(path, summary='保存全局 AI 助手配置')
    def save(body:ProviderSetting):
        with transaction(connect_db,True) as db:
            agent_setting_save(db, body.provider, body.url, body.agent,
                               body.token.get_secret_value() if body.token else '')
        return {'saved':True}
