import asyncio

import httpx
import pytest

from orbit_ai.main import create_app
from orbit_ai.provider import OllamaProvider


def test_status_endpoints_and_cors() -> None:
    async def exercise() -> None:
        app = create_app(OllamaProvider("http://127.0.0.1:11434", None))
        transport = httpx.ASGITransport(app=app)
        async with httpx.AsyncClient(transport=transport, base_url="http://test") as client:
            assert (await client.get("/health")).json() == {"status": "ok", "service": "ai"}
            assert (await client.get("/api/v1/ai/status")).json()["authority"] == "advisory"
            assert (await client.get("/api/v1/ai/model/status")).json()["status"] == "unconfigured"
            response = await client.get("/health", headers={"Origin": "https://example.com"})
            assert "access-control-allow-origin" not in response.headers

    asyncio.run(exercise())


def test_provider_rejects_remote_endpoint() -> None:
    with pytest.raises(ValueError):
        OllamaProvider("http://example.com", "model")
