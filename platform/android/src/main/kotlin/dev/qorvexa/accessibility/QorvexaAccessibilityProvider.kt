package dev.qorvexa.accessibility

import android.content.Context
import android.graphics.Rect
import android.os.Bundle
import android.view.View
import android.view.accessibility.AccessibilityEvent
import android.view.accessibility.AccessibilityNodeInfo
import android.view.accessibility.AccessibilityNodeProvider
import org.json.JSONObject

/** Immutable semantic node snapshot. Bounds are relative to the host view. */
data class QorvexaAccessibilityNode(
    val virtualId: Int,
    val path: LongArray,
    val parentVirtualId: Int?,
    val childVirtualIds: List<Int> = emptyList(),
    val role: Role,
    val label: String? = null,
    val value: String? = null,
    val description: String? = null,
    val hint: String? = null,
    val bounds: Rect,
    val focusable: Boolean = false,
    val focused: Boolean = false,
    val enabled: Boolean = true,
    val clickable: Boolean = false,
    val checkable: Boolean = false,
    val checked: Boolean = false,
    val editable: Boolean = false,
    val password: Boolean = false,
    val selected: Boolean = false,
    val required: Boolean = false,
    val invalid: Boolean = false,
    val liveRegion: LiveRegion = LiveRegion.OFF
) {
    enum class Role { APPLICATION, GROUP, BUTTON, TEXT, TEXT_INPUT, CHECKBOX, IMAGE }
    enum class LiveRegion { OFF, POLITE, ASSERTIVE }
}

/** Dispatches native assistive-technology actions into the Qorvexa host runtime. */
interface QorvexaAccessibilityActionSink {
    fun focus(path: LongArray): Boolean
    fun clearFocus(path: LongArray): Boolean
    fun activate(path: LongArray): Boolean
    fun setText(path: LongArray, text: String): Boolean
    fun setChecked(path: LongArray, checked: Boolean): Boolean
}


/** Typed commands passed by the Android adapter to a JNI/native action port. */
sealed class QorvexaNativeAction {
    data class Focus(val path: LongArray) : QorvexaNativeAction()
    data class ClearFocus(val path: LongArray) : QorvexaNativeAction()
    data class Activate(val path: LongArray) : QorvexaNativeAction()
    data class SetText(val path: LongArray, val text: String) : QorvexaNativeAction()
    data class SetChecked(val path: LongArray, val checked: Boolean) : QorvexaNativeAction()
}

/**
 * Implement this port with JNI or another native transport. Implementations
 * must synchronously copy path/text before returning and marshal runtime work
 * to the Qorvexa session's owning thread.
 */
fun interface QorvexaNativeActionPort {
    fun dispatch(action: QorvexaNativeAction): Boolean
}

/** Concrete Android action sink that forwards validated node paths to a native port. */
class QorvexaNativeAccessibilityActionSink(
    private val port: QorvexaNativeActionPort
) : QorvexaAccessibilityActionSink {
    @Volatile
    private var afterSuccessfulAction: (() -> Unit)? = null

    /**
     * Install after constructing the provider. A successful action immediately
     * refreshes its virtual-node snapshot from the native session.
     */
    fun setSnapshotRefresh(refresh: (() -> Unit)?) {
        afterSuccessfulAction = refresh
    }

    private fun dispatchAndRefresh(action: QorvexaNativeAction): Boolean {
        val handled = port.dispatch(action)
        if (handled) afterSuccessfulAction?.invoke()
        return handled
    }

    override fun focus(path: LongArray): Boolean =
        dispatchAndRefresh(QorvexaNativeAction.Focus(path.copyOf()))

    override fun clearFocus(path: LongArray): Boolean =
        dispatchAndRefresh(QorvexaNativeAction.ClearFocus(path.copyOf()))

    override fun activate(path: LongArray): Boolean =
        dispatchAndRefresh(QorvexaNativeAction.Activate(path.copyOf()))

    override fun setText(path: LongArray, text: String): Boolean =
        dispatchAndRefresh(QorvexaNativeAction.SetText(path.copyOf(), text))

    override fun setChecked(path: LongArray, checked: Boolean): Boolean =
        dispatchAndRefresh(QorvexaNativeAction.SetChecked(path.copyOf(), checked))
}

/**
 * Android virtual-node provider for Qorvexa's semantic UI tree.
 * The host must marshal action-sink calls onto the runtime's owning thread.
 */
class QorvexaAccessibilityProvider(
    private val host: View,
    private val actionSink: QorvexaAccessibilityActionSink
) : AccessibilityNodeProvider() {
    private val nodes = LinkedHashMap<Int, QorvexaAccessibilityNode>()
    private var accessibilityFocusedId: Int? = null

    @Synchronized
    fun submitSnapshot(snapshot: List<QorvexaAccessibilityNode>) {
        require(snapshot.all { it.virtualId > 0 }) { "virtual IDs must be positive" }
        require(snapshot.map { it.virtualId }.toSet().size == snapshot.size) {
            "virtual IDs must be unique"
        }
        val ids = snapshot.map { it.virtualId }.toSet()
        require(snapshot.all { node ->
            (node.parentVirtualId == null || node.parentVirtualId in ids) &&
                node.childVirtualIds.all { it in ids } &&
                node.bounds.width() >= 0 && node.bounds.height() >= 0 &&
                node.path.all { it >= 0 }
        }) { "snapshot contains invalid relationships, path, or bounds" }

        nodes.clear()
        snapshot.forEach { node ->
            nodes[node.virtualId] = node.copy(path = node.path.copyOf(), bounds = Rect(node.bounds))
        }
        if (accessibilityFocusedId !in nodes.keys) accessibilityFocusedId = null
        host.invalidate()
        host.sendAccessibilityEvent(AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED)
    }

    @Synchronized
    fun rootVirtualIds(): List<Int> =
        nodes.values.filter { it.parentVirtualId == null }.map { it.virtualId }

    @Synchronized
    override fun createAccessibilityNodeInfo(virtualViewId: Int): AccessibilityNodeInfo? {
        val node = nodes[virtualViewId] ?: return null
        val info = AccessibilityNodeInfo.obtain(host, virtualViewId)
        info.packageName = host.context.packageName
        info.className = className(node.role)
        info.setSource(host, virtualViewId)
        if (node.parentVirtualId == null) info.setParent(host)
        else info.setParent(host, node.parentVirtualId)
        node.childVirtualIds.forEach { childId -> info.addChild(host, childId) }

        info.text = node.value ?: node.label
        info.contentDescription = node.description ?: node.label
        info.hintText = node.hint
        info.isEnabled = node.enabled
        info.isFocusable = node.focusable
        info.isFocused = node.focused
        info.isAccessibilityFocused = accessibilityFocusedId == virtualViewId
        info.isContentInvalid = node.invalid
        info.liveRegion = when (node.liveRegion) {
            QorvexaAccessibilityNode.LiveRegion.OFF -> View.ACCESSIBILITY_LIVE_REGION_NONE
            QorvexaAccessibilityNode.LiveRegion.POLITE -> View.ACCESSIBILITY_LIVE_REGION_POLITE
            QorvexaAccessibilityNode.LiveRegion.ASSERTIVE -> View.ACCESSIBILITY_LIVE_REGION_ASSERTIVE
        }
        info.extras.putBoolean("dev.qorvexa.accessibility.REQUIRED", node.required)
        info.isSelected = node.selected
        info.isClickable = node.clickable
        info.isCheckable = node.checkable
        info.isChecked = node.checked
        info.isPassword = node.password
        info.isEditable = node.editable
        info.setBoundsInParent(Rect(node.bounds))
        info.isVisibleToUser = host.visibility == View.VISIBLE &&
            host.windowVisibility == View.VISIBLE

        if (node.focusable) info.addAction(AccessibilityNodeInfo.ACTION_FOCUS)
        if (node.clickable || node.role == QorvexaAccessibilityNode.Role.BUTTON ||
            node.checkable) info.addAction(AccessibilityNodeInfo.ACTION_CLICK)
        if (node.editable) {
            info.addAction(AccessibilityNodeInfo.AccessibilityAction.ACTION_SET_TEXT)
        }
        if (accessibilityFocusedId == virtualViewId) {
            info.addAction(AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS)
        } else {
            info.addAction(AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS)
        }
        return info
    }

    @Synchronized
    override fun findAccessibilityNodeInfosByText(
        text: String,
        virtualViewId: Int
    ): List<AccessibilityNodeInfo> {
        if (text.isBlank()) return emptyList()
        return nodes.values.asSequence()
            .filter { node ->
                (virtualViewId == View.NO_ID ||
                    node.virtualId == virtualViewId ||
                    isDescendantOf(node, virtualViewId)) &&
                    listOfNotNull(node.label, node.value, node.description)
                        .any { it.contains(text, ignoreCase = true) }
            }
            .mapNotNull { createAccessibilityNodeInfo(it.virtualId) }
            .toList()
    }

    @Synchronized
    override fun performAction(
        virtualViewId: Int,
        action: Int,
        arguments: Bundle?
    ): Boolean {
        val node = nodes[virtualViewId] ?: return false
        val path = node.path.copyOf()
        return when (action) {
            AccessibilityNodeInfo.ACTION_ACCESSIBILITY_FOCUS -> {
                if (accessibilityFocusedId == virtualViewId) return true
                val previous = accessibilityFocusedId
                accessibilityFocusedId = virtualViewId
                if (!actionSink.focus(path)) {
                    accessibilityFocusedId = previous
                    false
                } else {
                    sendVirtualEvent(virtualViewId, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUSED)
                    true
                }
            }
            AccessibilityNodeInfo.ACTION_CLEAR_ACCESSIBILITY_FOCUS -> {
                if (accessibilityFocusedId != virtualViewId) return false
                if (!actionSink.clearFocus(path)) return false
                accessibilityFocusedId = null
                sendVirtualEvent(virtualViewId, AccessibilityEvent.TYPE_VIEW_ACCESSIBILITY_FOCUS_CLEARED)
                true
            }
            AccessibilityNodeInfo.ACTION_FOCUS -> actionSink.focus(path)
            AccessibilityNodeInfo.ACTION_CLEAR_FOCUS -> actionSink.clearFocus(path)
            AccessibilityNodeInfo.ACTION_CLICK -> {
                val handled = if (node.checkable) actionSink.setChecked(path, !node.checked)
                    else actionSink.activate(path)
                if (handled) sendVirtualEvent(virtualViewId, AccessibilityEvent.TYPE_VIEW_CLICKED)
                handled
            }
            AccessibilityNodeInfo.ACTION_SET_TEXT -> {
                val text = arguments?.getCharSequence(
                    AccessibilityNodeInfo.ACTION_ARGUMENT_SET_TEXT_CHARSEQUENCE
                )?.toString() ?: return false
                val handled = actionSink.setText(path, text)
                if (handled) sendVirtualEvent(virtualViewId, AccessibilityEvent.TYPE_VIEW_TEXT_CHANGED)
                handled
            }
            else -> false
        }
    }

    private fun isDescendantOf(node: QorvexaAccessibilityNode, ancestorId: Int): Boolean {
        var parent = node.parentVirtualId
        while (parent != null) {
            if (parent == ancestorId) return true
            parent = nodes[parent]?.parentVirtualId
        }
        return false
    }

    private fun sendVirtualEvent(virtualId: Int, eventType: Int) {
        val node = nodes[virtualId] ?: return
        val event = AccessibilityEvent.obtain(eventType)
        event.packageName = host.context.packageName
        event.className = className(node.role)
        event.isEnabled = node.enabled
        event.setSource(host, virtualId)
        host.parent?.requestSendAccessibilityEvent(host, event)
    }

    private fun className(role: QorvexaAccessibilityNode.Role): String = when (role) {
        QorvexaAccessibilityNode.Role.APPLICATION,
        QorvexaAccessibilityNode.Role.GROUP -> "android.view.View"
        QorvexaAccessibilityNode.Role.BUTTON -> "android.widget.Button"
        QorvexaAccessibilityNode.Role.TEXT -> "android.widget.TextView"
        QorvexaAccessibilityNode.Role.TEXT_INPUT -> "android.widget.EditText"
        QorvexaAccessibilityNode.Role.CHECKBOX -> "android.widget.CheckBox"
        QorvexaAccessibilityNode.Role.IMAGE -> "android.widget.ImageView"
    }
}

/** View that exposes the Qorvexa virtual semantic tree to Android accessibility. */
class QorvexaAccessibilityHostView(
    context: Context,
    actionSink: QorvexaAccessibilityActionSink
) : View(context) {
    val qorvexaProvider = QorvexaAccessibilityProvider(this, actionSink)

    init {
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_YES
        isFocusable = true
    }

    override fun getAccessibilityNodeProvider(): AccessibilityNodeProvider = qorvexaProvider

    override fun onInitializeAccessibilityNodeInfo(info: AccessibilityNodeInfo) {
        super.onInitializeAccessibilityNodeInfo(info)
        info.className = "android.view.ViewGroup"
        qorvexaProvider.rootVirtualIds().forEach { info.addChild(this, it) }
    }
}


/**
 * JNI-backed native action port. The Rust library must be packaged as
 * libqorvexa.so for each Android ABI supported by the consuming application.
 */
class QorvexaJniNativeActionPort private constructor(
    private val handle: Long
) : QorvexaNativeActionPort, AutoCloseable {
    @Volatile
    private var closed = false

    override fun dispatch(action: QorvexaNativeAction): Boolean {
        if (closed) return false
        val kind: Int
        val path: LongArray
        val text: String
        val checked: Boolean
        when (action) {
            is QorvexaNativeAction.Focus -> {
                kind = ACTION_FOCUS; path = action.path; text = ""; checked = false
            }
            is QorvexaNativeAction.ClearFocus -> {
                kind = ACTION_CLEAR_FOCUS; path = action.path; text = ""; checked = false
            }
            is QorvexaNativeAction.Activate -> {
                kind = ACTION_ACTIVATE; path = action.path; text = ""; checked = false
            }
            is QorvexaNativeAction.SetText -> {
                kind = ACTION_SET_TEXT; path = action.path; text = action.text; checked = false
            }
            is QorvexaNativeAction.SetChecked -> {
                kind = ACTION_SET_CHECKED; path = action.path; text = ""; checked = action.checked
            }
        }
        return nativeDispatch(handle, kind, path.copyOf(), text, checked)
    }

    @Synchronized
    override fun close() {
        if (!closed) {
            closed = true
            nativeDestroySession(handle)
        }
    }

    /**
     * Apply the host view's latest logical size to native layout, then refresh
     * TalkBack bounds. Call from the host view's onSizeChanged callback.
     */
    fun resize(width: Float, height: Float, provider: QorvexaAccessibilityProvider): Boolean {
        if (closed || !width.isFinite() || !height.isFinite() ||
            width <= 0f || height <= 0f || width > 4096f || height > 4096f) return false
        if (!nativeResizeSession(handle, width, height)) return false
        return publishAccessibilitySnapshot(provider)
    }

    /**
     * Pull the latest native semantic tree and publish it to Android's virtual-node provider.
     * Call after creation and after every successful UI action or viewport/layout change.
     */
    fun publishAccessibilitySnapshot(provider: QorvexaAccessibilityProvider): Boolean {
        if (closed) return false
        val encoded = nativeAccessibilitySnapshot(handle) ?: return false
        return try {
            val root = JSONObject(encoded)
            if (root.optInt("version", 0) != 1) return false
            val array = root.getJSONArray("nodes")
            if (array.length() > 10000) return false
            val snapshot = ArrayList<QorvexaAccessibilityNode>(array.length())
            for (index in 0 until array.length()) {
                val item = array.getJSONObject(index)
                val pathJson = item.getJSONArray("path")
                if (pathJson.length() > 1024) return false
                val path = LongArray(pathJson.length()) { pathJson.getLong(it) }
                val childrenJson = item.getJSONArray("childVirtualIds")
                val children = List(childrenJson.length()) { childrenJson.getInt(it) }
                val parent = if (item.isNull("parentVirtualId")) null
                    else item.getInt("parentVirtualId")
                val liveRegion = when (item.optString("liveRegion", "OFF")) {
                    "POLITE" -> QorvexaAccessibilityNode.LiveRegion.POLITE
                    "ASSERTIVE" -> QorvexaAccessibilityNode.LiveRegion.ASSERTIVE
                    else -> QorvexaAccessibilityNode.LiveRegion.OFF
                }
                snapshot += QorvexaAccessibilityNode(
                    virtualId = item.getInt("virtualId"),
                    path = path,
                    parentVirtualId = parent,
                    childVirtualIds = children,
                    role = QorvexaAccessibilityNode.Role.valueOf(item.getString("role")),
                    label = item.optionalString("label"),
                    value = item.optionalString("value"),
                    description = item.optionalString("description"),
                    hint = item.optionalString("hint"),
                    bounds = Rect(
                        item.getInt("left"), item.getInt("top"),
                        item.getInt("right"), item.getInt("bottom")
                    ),
                    focusable = item.optBoolean("focusable"),
                    focused = item.optBoolean("focused"),
                    enabled = item.optBoolean("enabled", true),
                    clickable = item.optBoolean("clickable"),
                    checkable = item.optBoolean("checkable"),
                    checked = item.optBoolean("checked"),
                    editable = item.optBoolean("editable"),
                    password = item.optBoolean("password"),
                    selected = item.optBoolean("selected"),
                    required = item.optBoolean("required"),
                    invalid = item.optBoolean("invalid"),
                    liveRegion = liveRegion
                )
            }
            provider.submitSnapshot(snapshot)
            true
        } catch (_: Exception) {
            false
        }
    }

    /**
     * Bind automatic post-action refresh and publish the initial snapshot.
     * Construct the action sink and host view/provider before calling this.
     */
    fun attachAccessibility(
        sink: QorvexaNativeAccessibilityActionSink,
        provider: QorvexaAccessibilityProvider
    ): Boolean {
        if (closed) return false
        sink.setSnapshotRefresh { publishAccessibilitySnapshot(provider) }
        return publishAccessibilitySnapshot(provider)
    }

    private fun JSONObject.optionalString(name: String): String? =
        if (isNull(name)) null else optString(name).takeUnless { it == "null" }

    private external fun nativeResizeSession(handle: Long, width: Float, height: Float): Boolean

    private external fun nativeAccessibilitySnapshot(handle: Long): String?

    private external fun nativeDispatch(
        handle: Long,
        kind: Int,
        path: LongArray,
        text: String,
        checked: Boolean
    ): Boolean

    companion object {
        private const val ACTION_FOCUS = 1
        private const val ACTION_CLEAR_FOCUS = 2
        private const val ACTION_ACTIVATE = 3
        private const val ACTION_SET_TEXT = 4
        private const val ACTION_SET_CHECKED = 5

        init {
            System.loadLibrary("qorvexa")
        }

        @JvmStatic
        private external fun nativeCreateSession(
            source: String,
            width: Float,
            height: Float
        ): Long

        @JvmStatic
        private external fun nativeDestroySession(handle: Long)

        /** Returns null if source parsing, layout validation, or native setup fails. */
        fun create(source: String, width: Float, height: Float): QorvexaJniNativeActionPort? {
            val handle = nativeCreateSession(source, width, height)
            return if (handle > 0L) QorvexaJniNativeActionPort(handle) else null
        }
    }
}
