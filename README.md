# 荣耀推送 · Kotlin / Rust / Rust

[![CI](https://github.com/cute-rui/honor-push-sdk/actions/workflows/ci.yml/badge.svg)](https://github.com/cute-rui/honor-push-sdk/actions/workflows/ci.yml)

面向中国大陆荣耀手机的非官方推送集成。支持按安装实例发送通知栏消息或透传字符串。每个网关进程服务一个荣耀应用。

| 模块 | 用途 |
| --- | --- |
| [Android 客户端](android/client) | Kotlin 封装荣耀 Push SDK，申请和更新 PushToken、上报网关、接收透传、解绑 |
| [推送网关](crates/server) | Rust / Axum 服务，SQLite 保存绑定，管理荣耀鉴权和发送 |
| [业务 SDK](crates/sdk) | Rust 异步客户端，签发或撤销设备凭证、发送消息 |
| [示例 App](android/sample) | 手动输入测试网关地址及单设备凭证，观察注册结果与透传消息 |

## 接入顺序

1. 在[荣耀开发者平台](https://developer.honor.com/cn/docs/11002/guides/sdk-overview)为应用开通推送，核对包名、签名证书和应用 ID。网关需要该应用的 Client ID 和 Client Secret。
2. 部署网关。业务后端在用户登录后分配唯一安装 ID，调用 `provision`，只向该登录设备返回 `credential`。应用服务端负责校验用户和安装实例的归属，禁止客户端自行指定他人的 ID。
3. App 在征得用户同意后调用 `HonorPush.start`。它会向荣耀申请 PushToken，并通过 HTTPS 把令牌绑定到网关。后续启动复用同一凭证。收到 `onRegistered` 即可用业务 SDK 发送。
4. 通知点击后打开应用首页。透传消息由监听器接收。退出登录时，后端先按安装 ID 调用 `revoke`，客户端调用 `stop`，再清除本地凭证。

**重新调用 `provision` 会立即撤销该 ID 的旧凭证并清空旧 Token。** 不要在每次启动时重新签发。单个用户有多台手机时，业务后端应分别记录每个安装 ID。一个 PushToken 同时只能绑定一个 ID，换账号先解除旧绑定。

## 获取 CI 产物并部署

进入 [GitHub Actions](https://github.com/cute-rui/honor-push-sdk/actions/workflows/ci.yml)，打开通过的运行记录，在 Artifacts 下载所需文件。所有构建、测试和验证由 GitHub 托管的 runner 执行。

| 产物 | 内容 |
| --- | --- |
| `server-linux-x86_64` | Linux x86-64 服务 `honor-push-server` 和业务 SDK 命令行示例 `examples/push` |
| `honor-push-server-linux-amd64`、`honor-push-server-linux-arm64` | 对应架构的 Docker 镜像归档、SHA-256 校验文件和 Compose 配置 |
| `rust-sdk` | Cargo 生成的 `.crate` 源码包 |
| `android-client` | `client-release.aar` 和 `sample-debug.apk` |

### 网关配置

通过部署系统注入环境变量，将数据库目录限制为仅服务账号可读写。容器与可执行文件均需要前四个值。

| 环境变量 | 取值 |
| --- | --- |
| `HONOR_APP_ID` | 荣耀应用 ID，数字字符串 |
| `HONOR_CLIENT_ID`、`HONOR_CLIENT_SECRET` | 对应该应用的推送鉴权凭据 |
| `PUSH_API_KEY` | 网关和业务后端共享的高熵随机密钥，至少 32 个可见 ASCII 字符，不含空格 |
| `PUSH_BIND` | 直接运行默认 `127.0.0.1:8080`，容器内默认 `0.0.0.0:8080` |
| `PUSH_DB` | SQLite 文件路径，直接运行默认 `push.sqlite`，容器内默认 `/data/push.sqlite` |
| `PUSH_ORIGIN` | 仅命令行示例读取，默认 `http://127.0.0.1:8080` |

### 使用最小容器镜像

下载匹配主机架构的镜像产物并解压 GitHub 提供的 ZIP。把 `HONOR_APP_ID`、`HONOR_CLIENT_ID`、`HONOR_CLIENT_SECRET` 和 `PUSH_API_KEY` 注入部署环境，或放在同目录、权限为 `0600` 的 `.env` 中。以 AMD64 为例，ARM64 主机将文件名中的 `amd64` 改为 `arm64`。

```sh
docker load -i honor-push-server-linux-amd64.tar.gz
docker compose up -d --no-build --pull never
```

[Compose](compose.yaml) 只在宿主机的 `127.0.0.1:8080` 发布端口，可通过 `PUSH_PORT` 调整宿主端口。网关以 `65532:65532` 运行，根文件系统只读，SQLite 使用 `push-data` 命名卷。升级时在相同目录载入新镜像并重新执行上面的启动命令。保留数据卷，避免使用 `docker compose down -v`。改用宿主目录挂载时，需允许 UID 65532 写入该目录。

[Dockerfile](Dockerfile) 在构建阶段使用 musl 静态链接 Rust 服务和 SQLite，运行阶段默认使用 [Chainguard Static](https://images.chainguard.dev/directory/image/static/overview)。可通过 Actions 仓库变量 `PUSH_RUNTIME_IMAGE` 指定 runner 能读取的其他兼容静态基础镜像，支持使用 `@sha256` 固定版本。公开 CI 的日志和产物中会显示基础镜像名，请勿在地址中填写凭据。

CI 分别在两种原生架构上检查静态链接、容器权限和文件内容，启动网关，验证设备鉴权和容器重建后的数据持久化，并导出和重新加载镜像以核对镜像 ID。

### 直接运行 Linux 可执行文件

在受信任的 Linux x86-64 主机上解压 `server-linux-x86_64`。

```sh
umask 077
chmod +x honor-push-server examples/push
./honor-push-server
```

网关本身监听 HTTP。用反向代理终止 TLS，手机侧只需公开 `PUT /v1/device` 和 `DELETE /v1/device`。将 `/v1/devices` 及其子路径留在受信任的业务网络，在代理层限制请求频率，关闭请求体和鉴权头日志。SQLite 只保存设备凭证摘要，但发送所需的 PushToken 以原文保存，请保护磁盘及备份。

## Rust 业务端

```toml
[dependencies]
honor-push-sdk = { git = "https://github.com/cute-rui/honor-push-sdk", branch = "main" }
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

```rust
use honor_push_sdk::{Client, Error, Message};

async fn enroll(client: &Client, installation: &str) -> Result<String, Error> {
    // 通过已认证的业务接口返回给当前设备，避免写入日志。
    Ok(client.provision(installation).await?.credential)
}

async fn notify(client: &Client, installation: &str) -> Result<(), Error> {
    let receipt = client.send(installation, Message::notification("订单已发货", "点击查看物流")).await?;
    println!("Honor request ID = {:?}", receipt.request_id);
    client.send(installation, Message::data(r#"{"event":"order_changed"}"#)).await?;
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let client = Client::new("https://push.internal.example", std::env::var("PUSH_API_KEY")?)?;
    // 使用已完成注册的安装 ID。enroll 在首次登录或凭证轮换时调用。
    notify(&client, "installation_42").await?;
    Ok(())
}
```

[完整命令行示例](crates/sdk/examples/push.rs)支持 `provision ID`、`notify ID 标题 正文`、`data ID 内容` 和 `revoke ID`。其中 `provision` 向标准输出写入明文设备凭证，务必通过受保护的通道交付。

## Kotlin 客户端

应用最低 API 23。将 AAR 放入应用的 `libs`，在 `settings.gradle.kts` 的 `dependencyResolutionManagement.repositories` 中添加荣耀 Maven 仓。保留 Google 和 Maven Central。

```kotlin
maven("https://developer.honor.com/repo/") {
    content { includeGroup("com.hihonor.mcs") }
}
```

在应用的 `build.gradle.kts` 中配置 App ID 和运行依赖。AAR 不内嵌第三方依赖。

```kotlin
android {
    defaultConfig {
        manifestPlaceholders["honorAppId"] = "替换为荣耀应用ID"
    }
}
dependencies {
    implementation(files("libs/client-release.aar"))
    implementation("com.hihonor.mcs:push:10.0.31.302")
    implementation("com.squareup.okhttp3:okhttp:4.12.0")
}
```

库清单已声明 App ID 占位符、网络权限、通知权限及非导出的 `PushService`。宿主自行处理 Android 13 及以上的通知运行时权限。在主线程调用以下代码，推荐在应用进程启动且已恢复授权和登录态后尽早注册，以接收后台透传。

```kotlin
import android.app.Application
import io.github.cuterui.honorpush.HonorPush

fun connect(app: Application, credential: String) {
    HonorPush.start(app, "https://push.example.com", credential, object : HonorPush.Listener {
        override fun onRegistered() { /* 网关已保存当前 Token */ }
        override fun onData(messageId: Long, data: String) { /* 校验内容后交给业务层 */ }
        override fun onError(error: Exception) { /* 网络恢复后重试，凭证失效时向后端申请 */ }
    })
}
```

- 监听器在主线程执行。客户端不持久化凭证，宿主需要安全保存或从登录会话恢复。监听器尚未安装时不缓存透传。
- `stop()` 仅解绑本地监听器。设备主动解除绑定可调用 `unregister { result -> … }`，失败时让业务后端执行 `revoke`。撤回同意时，可在已初始化的设备上另调用 `deleteHonorToken` 注销荣耀侧令牌。
- 示例 App 仅在当前 Activity 活跃期间监听，默认包名为 `io.github.cuterui.sample`，App ID 是占位值。可在 Actions Variables 设置 `SAMPLE_PACKAGE` 和 `SAMPLE_HONOR_APP_ID` 后重新运行 CI。这两项会进入公开构建产物。真机接入还需匹配该 APK 的签名证书，CI 默认使用临时调试签名。

## HTTP 约定与失败处理

所有鉴权使用 `Authorization: Bearer <凭证>`。有正文的请求使用 JSON。ID 允许 1–128 个英文字母、数字、下划线或短横线。

| 接口 | 权限 | 请求及结果 |
| --- | --- | --- |
| `GET /healthz` | 无 | 进程存活返回 204 |
| `POST /v1/devices` | 业务密钥 | `{"device_id":"phone1"}` → `device_id`、`credential` |
| `PUT /v1/device` | 设备凭证 | `{"token":"…"}` → 204，覆盖自身 Token |
| `DELETE /v1/device` | 设备凭证 | 204，注销自身凭证和绑定 |
| `DELETE /v1/devices/{id}` | 业务密钥 | 204，幂等撤销 |
| `POST /v1/devices/{id}/messages` | 业务密钥 | `{"kind":"notification","title":"标题","body":"正文"}` 或 `{"kind":"data","data":"内容"}` → `request_id` |

成功代表荣耀受理请求，无法证明手机已展示或读取。发送前按完整荣耀请求体限制 4096 字节。网关缓存应用级 Access Token，鉴权明确被拒时只重新获取并重试一次。超时或上游异常可能已送达，避免盲目重发。

业务错误通过 Rust 的 `Error::Rejected` 返回 HTTP 状态与 `problem`，其中可包含 `honor_code`。401 表示凭证无效，404 表示尚未绑定，409 表示 Token 已被另一安装占用，410 表示荣耀明确报告当前 Token 过期，413 表示消息过大，502 或 504 表示上游错误或超时。仅明确过期的 Token 会被清除，并保留设备凭证供更新。

## CI 与真实设备边界

[常规 CI](.github/workflows/ci.yml) 在 push、PR 和手动运行时检查 Rust 格式、Clippy、测试和发布包，校验荣耀 AAR、Android 清单、Lint、单元测试及打包。跨语言任务启动已打包的网关，通过 Rust SDK 签发临时凭证，再用 Kotlin 完成注册、刷新、注销及旧凭证拒绝测试。荣耀云端通过测试替身覆盖，常规任务不需要真实密钥。

[Honor live acceptance](.github/workflows/live.yml) 仅允许从 main 手动触发并勾选确认。将同一测试应用的 `HONOR_APP_ID`、`HONOR_CLIENT_ID`、`HONOR_CLIENT_SECRET`、`HONOR_PUSH_TOKEN` 放入受保护的 `honor-live` 环境 Secrets。最后一项是测试手机的荣耀 PushToken。工作流通过临时网关发送一条真实通知，会使用推送配额。它只检查荣耀 API 受理结果，未接入真机送达回执。切勿把密钥或 PushToken 写入工作流输入、Issue、日志或提交记录。

### 官方参考

- [荣耀推送接入概览](https://developer.honor.com/cn/docs/11002/guides/sdk-overview) · [客户端能力](https://developer.honor.com/cn/docs/11002/guides/sdk-base-api) · [SDK 版本与校验值](https://developer.honor.com/cn/docs/11002/guides/version-history)
- [发送下行消息](https://developer.honor.com/cn/docs/11002/guides/cloud-base-api) · [HonorMessageService](https://developer.honor.com/cn/docs/11002/reference/com.hihonor.push.sdk.HonorMessageService/HonorMessageService) · [SDK 合规使用说明](https://developer.honor.com/cn/docs/11002/guides/sdk-compliance-instructions)
