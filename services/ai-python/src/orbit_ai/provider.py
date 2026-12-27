from typing import Literal, Protocol
from urllib.parse import urlsplit

import httpx
from pydantic import BaseModel


class ModelStatus(BaseModel):
    provider: str
    model: str | None = None
    status: Literal["unconfigured", "available", "unavailable"]


class ModelProvider(Protocol):
    async def status(self) -> ModelStatus: ...


class OllamaProvider:
    def __init__(self, base_url: str, model: str | None) -> None:
        url = urlsplit(base_url)
        if (
            url.scheme != "http"
            or url.hostname not in {"localhost", "127.0.0.1", "::1"}
            or url.username
            or url.password
            or (url.port is not None and url.port == 0)
            or url.query
            or url.fragment
            or url.path not in {"", "/"}
        ):
            raise ValueError("Model provider must use a loopback HTTP origin")
        self.base_url = base_url.rstrip("/")
        self.model = model

    async def status(self) -> ModelStatus:
        if not self.model:
            return ModelStatus(provider="ollama", status="unconfigured")
        try:
            async with httpx.AsyncClient(timeout=2.0, trust_env=False) as client:
                response = await client.get(f"{self.base_url}/api/tags")
                response.raise_for_status()
                names = {item["name"] for item in response.json()["models"]}
            available = self.model in names or f"{self.model}:latest" in names
        except (httpx.HTTPError, ValueError, KeyError, TypeError):
            available = False
        return ModelStatus(
            provider="ollama",
            model=self.model,
            status="available" if available else "unavailable",
        )
