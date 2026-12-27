import os

from fastapi import FastAPI
from fastapi.middleware.cors import CORSMiddleware
from pydantic import BaseModel

from orbit_ai.provider import ModelProvider, ModelStatus, OllamaProvider


class Health(BaseModel):
    status: str
    service: str


class AIStatus(BaseModel):
    orchestration: str
    authority: str


def create_app(provider: ModelProvider | None = None) -> FastAPI:
    origin = os.getenv("ORBIT_WEB_ORIGIN", "http://127.0.0.1:5173")
    from urllib.parse import urlsplit

    url = urlsplit(origin)
    if (
        url.scheme != "http"
        or url.hostname not in {"localhost", "127.0.0.1", "::1"}
        or not url.port
        or url.username
        or url.password
        or url.path
        or url.query
        or url.fragment
    ):
        raise ValueError("ORBIT_WEB_ORIGIN must be a loopback HTTP origin with a port")
    model_provider = provider or OllamaProvider(
        os.getenv("ORBIT_OLLAMA_URL", "http://127.0.0.1:11434"),
        os.getenv("ORBIT_OLLAMA_MODEL") or None,
    )
    app = FastAPI(title="ORBIT AI", version="0.1.0")
    app.add_middleware(
        CORSMiddleware, allow_origins=[origin], allow_methods=["GET"], allow_headers=[]
    )

    @app.get("/health")
    async def health() -> Health:
        return Health(status="ok", service="ai")

    @app.get("/api/v1/ai/status")
    async def ai_status() -> AIStatus:
        return AIStatus(orchestration="not_implemented", authority="advisory")

    @app.get("/api/v1/ai/model/status")
    async def model_status() -> ModelStatus:
        return await model_provider.status()

    return app


app = create_app()
