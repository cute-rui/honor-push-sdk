package io.github.cuterui.honorpush

import android.content.Context
import android.os.Handler
import android.os.Looper
import com.hihonor.push.sdk.HonorMessageService
import com.hihonor.push.sdk.HonorPushCallback
import com.hihonor.push.sdk.HonorPushClient
import com.hihonor.push.sdk.HonorPushDataMsg
import java.util.concurrent.Executors

/** One active installation per process. Listener methods run on the main thread. */
object HonorPush {
    interface Listener {
        fun onRegistered()
        fun onData(messageId: Long, data: String)
        fun onError(error: Exception)
    }

    private class Session(val api: DeviceApi, val listener: Listener) {
        var refreshed = false
    }

    private val main = Handler(Looper.getMainLooper())
    private val network = Executors.newSingleThreadExecutor()
    @Volatile private var active: Session? = null

    /** Call on the main thread after consent, and again on each authenticated app launch. */
    fun start(context: Context, origin: String, credential: String, listener: Listener) {
        checkMain()
        active = null
        try {
            val session = Session(DeviceApi(origin, credential), listener)
            val client = HonorPushClient.getInstance()
            val app = context.applicationContext
            if (!client.checkSupportHonorPush(app)) {
                listener.onError(UnsupportedOperationException("HONOR Push unavailable"))
                return
            }
            active = session
            client.init(app, false)
            client.getPushToken(object : HonorPushCallback<String> {
                override fun onSuccess(token: String) {
                    main.post {
                        if (active === session && !session.refreshed) upload(session, token)
                    }
                }

                override fun onFailure(code: Int, message: String?) {
                    main.post {
                        if (active === session && !session.refreshed) {
                            listener.onError(IllegalStateException("HONOR Push $code"))
                        }
                    }
                }
            })
        } catch (error: Exception) {
            active = null
            listener.onError(error)
        }
    }

    /** Detach callbacks only. The server binding is preserved. */
    fun stop() {
        checkMain()
        active = null
    }

    /** Remove the server binding and invalidate its credential. Re-provision before reuse. */
    fun unregister(done: (Result<Unit>) -> Unit) {
        checkMain()
        val session = active
        if (session == null) {
            done(Result.failure(IllegalStateException("No active session")))
            return
        }
        active = null
        network.execute {
            val result = runCatching { session.api.unregister() }
            main.post { done(result) }
        }
    }

    /** Optional after consent withdrawal. Call after SDK initialization. */
    fun deleteHonorToken(done: (Result<Unit>) -> Unit) {
        stop()
        HonorPushClient.getInstance().deletePushToken(object : HonorPushCallback<Void> {
            override fun onSuccess(value: Void?) {
                main.post { done(Result.success(Unit)) }
            }

            override fun onFailure(code: Int, message: String?) {
                main.post { done(Result.failure(IllegalStateException("HONOR Push $code"))) }
            }
        })
    }

    internal fun onRefresh(token: String) {
        val session = active ?: return
        main.post {
            if (active === session) {
                session.refreshed = true
                upload(session, token)
            }
        }
    }

    internal fun onData(id: Long, data: String) {
        val session = active ?: return
        main.post {
            if (active === session) session.listener.onData(id, data)
        }
    }

    private fun upload(session: Session, token: String) {
        network.execute {
            if (active !== session) return@execute
            val error = try {
                session.api.register(token)
                null
            } catch (e: Exception) {
                e
            }
            main.post {
                if (active === session) {
                    if (error == null) session.listener.onRegistered()
                    else session.listener.onError(error)
                }
            }
        }
    }

    private fun checkMain() {
        check(Looper.myLooper() == Looper.getMainLooper()) { "Call on main thread" }
    }
}

class PushService : HonorMessageService() {
    override fun onNewToken(token: String) = HonorPush.onRefresh(token)
    override fun onMessageReceived(message: HonorPushDataMsg) {
        HonorPush.onData(message.msgId, message.data.orEmpty())
    }
}
