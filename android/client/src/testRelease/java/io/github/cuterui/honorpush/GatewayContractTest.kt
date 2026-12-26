package io.github.cuterui.honorpush

import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test
import java.io.IOException

/** The contract job provisions a disposable device via the compiled Rust SDK. */
class GatewayContractTest {
    @Test fun provisionedDeviceCanRotateThenInvalidateItsCredential() {
        val api = DeviceApi(
            checkNotNull(System.getenv("PUSH_ORIGIN")),
            checkNotNull(System.getenv("DEVICE_CREDENTIAL")),
        )
        api.register("contract-token-1")
        api.register("contract-token-2")
        api.unregister()
        val error = assertThrows(IOException::class.java) { api.register("contract-token-3") }
        assertEquals("Gateway HTTP 401", error.message)
    }
}
