package io.github.cuterui.honorpush

import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.json.JSONObject
import java.io.IOException
import java.util.concurrent.TimeUnit

/** The device secret is never part of the URL or an error message. */
internal class DeviceApi(origin: String, private val credential: String) {
    private val endpoint = origin.toHttpUrl().let { url ->
        require(url.isHttps || url.host in setOf("localhost", "127.0.0.1", "::1"))
        require(url.username.isEmpty() && url.password.isEmpty() && url.encodedPath == "/")
        require(url.query == null && url.fragment == null)
        require(credential.matches(Regex("[a-zA-Z0-9]{48}")))
        url.newBuilder().addPathSegments("v1/device").build()
    }

    fun register(token: String) {
        require(token.isNotBlank())
        val json = JSONObject().put("token", token).toString()
        execute(request().put(json.toRequestBody("application/json".toMediaType())))
    }

    fun unregister() = execute(request().delete())

    private fun request() = Request.Builder().url(endpoint)
        .header("Authorization", "Bearer $credential")

    private fun execute(request: Request.Builder) {
        http.newCall(request.build()).execute().use {
            if (it.code != 204) throw IOException("Gateway HTTP ${it.code}")
        }
    }

    private companion object {
        val http = OkHttpClient.Builder()
            .callTimeout(15, TimeUnit.SECONDS)
            .followRedirects(false)
            .followSslRedirects(false)
            .build()
    }
}
