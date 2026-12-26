package io.github.cuterui.honorpush

import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test
import java.io.IOException

class DeviceApiTest {
    private val credential = "C".repeat(48)

    @Test fun registerRefreshAndRevoke() {
        MockWebServer().use { server ->
            repeat(3) { server.enqueue(MockResponse().setResponseCode(204)) }
            val api = DeviceApi(server.url("/").toString(), credential)
            for (token in listOf("first", "next+/=")) {
                api.register(token)
                val req = server.takeRequest()
                assertEquals("PUT", req.method)
                assertEquals("/v1/device", req.path)
                assertEquals("Bearer $credential", req.getHeader("Authorization"))
                assertEquals(token, JSONObject(req.body.readUtf8()).getString("token"))
            }
            api.unregister()
            val req = server.takeRequest()
            assertEquals("DELETE", req.method)
            assertEquals("Bearer $credential", req.getHeader("Authorization"))
        }
    }

    @Test fun rejectsRedirectsAndDoesNotExposeSecretInErrors() {
        MockWebServer().use { server ->
            server.enqueue(MockResponse().setResponseCode(307).addHeader("Location", "/other"))
            val api = DeviceApi(server.url("/").toString(), credential)
            val error = assertThrows(IOException::class.java) { api.register("token") }
            assertEquals("Gateway HTTP 307", error.message)
            assertEquals(1, server.requestCount)
        }
    }

    @Test fun rejectsInsecureOriginAndBadCredentials() {
        for (origin in listOf("http://public.example", "https://bad@host", "https://host/a")) {
            assertThrows(IllegalArgumentException::class.java) { DeviceApi(origin, credential) }
        }
        assertThrows(IllegalArgumentException::class.java) { DeviceApi("https://host", "invalid") }
    }
}
