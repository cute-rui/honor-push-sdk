package io.github.cuterui.sample

import android.Manifest
import android.app.Activity
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.text.InputType
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import io.github.cuterui.honorpush.HonorPush

class MainActivity : Activity(), HonorPush.Listener {
    private lateinit var status: TextView

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        val column = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            val space = (24 * resources.displayMetrics.density).toInt()
            setPadding(space, space * 2, space, space)
        }
        setContentView(ScrollView(this).apply { addView(column) })
        column.addView(TextView(this).apply {
            text = "荣耀推送"
            textSize = 28f
        })
        column.addView(TextView(this).apply {
            text = "启用后将向荣耀申请推送令牌并上传到指定网关。仅使用可信网关和单台测试设备凭证。"
        })
        val origin = EditText(this).apply {
            hint = "https://push.example.com"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI
        }
        val secret = EditText(this).apply {
            hint = "设备凭证（48 位）"
            inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD
            isSaveEnabled = false
        }
        status = TextView(this).apply { text = "等待启用" }
        column.addView(origin)
        column.addView(secret)
        column.addView(Button(this).apply {
            text = "同意并注册"
            setOnClickListener {
                if (Build.VERSION.SDK_INT >= 33 &&
                    checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
                ) {
                    requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1)
                }
                status.text = "正在注册…"
                HonorPush.start(applicationContext, origin.text.toString().trim(), secret.text.toString().trim(), this@MainActivity)
                secret.text.clear()
            }
        })
        column.addView(Button(this).apply {
            text = "解除绑定"
            setOnClickListener {
                HonorPush.unregister { result ->
                    status.text = if (result.isSuccess) "已解除绑定" else "解绑失败，请在业务后端撤销凭证"
                }
            }
        })
        column.addView(status)
    }

    override fun onRegistered() {
        status.text = "已绑定，等待消息"
    }

    override fun onData(messageId: Long, data: String) {
        status.text = "透传消息 #$messageId\n$data"
    }

    override fun onError(error: Exception) {
        status.text = when (error) {
            is IllegalArgumentException -> "请检查 HTTPS 地址和设备凭证"
            is UnsupportedOperationException -> "当前手机不支持荣耀推送"
            else -> "注册失败，${error.javaClass.simpleName}"
        }
    }

    override fun onDestroy() {
        HonorPush.stop()
        super.onDestroy()
    }
}
