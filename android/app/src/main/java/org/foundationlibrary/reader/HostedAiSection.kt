@file:OptIn(ExperimentalLayoutApi::class)

package org.foundationlibrary.reader

import androidx.compose.ui.semantics.editableText
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.TextObfuscationMode
import androidx.compose.foundation.text.input.clearText
import androidx.compose.material3.OutlinedSecureTextField
import androidx.compose.material.icons.filled.Check
import androidx.compose.material3.Icon
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Delete
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.launch
import org.foundationlibrary.reader.rust.HostedAiKeyMissingException
import org.foundationlibrary.reader.rust.HostedAiKeyStorageException
import org.foundationlibrary.reader.rust.RustHostedAi
import org.foundationlibrary.reader.rust.host
import uniffi.wiki_ffi.HostedAiException
import uniffi.wiki_ffi.HostedAiProvider

/** User-facing text for a hosted-AI failure. Never includes key material. */
fun hostedAiErrorMessage(error: Throwable): String = when (error) {
    is HostedAiKeyMissingException -> "Save an API key for this provider first."
    is HostedAiKeyStorageException -> error.message ?: "Secure key storage failed."
    is IllegalArgumentException -> "That does not look like a valid API key."
    is HostedAiException.InvalidKey -> "That does not look like a valid API key."
    is HostedAiException.InvalidRequest -> "Enter a valid model name."
    is HostedAiException.NotReady ->
        "Secure connections are not available on this device yet."
    is HostedAiException.Rejected ->
        "The provider refused the request. Check the API key and model name."
    is HostedAiException.WorkingOffline -> WORK_OFFLINE_BLOCKS_SERVER_SETTINGS
    is HostedAiException.Timeout -> "The provider did not respond in time."
    is HostedAiException.Network ->
        "Could not connect securely. Check the network connection."
    is HostedAiException.InvalidResponse -> "The provider sent an unexpected response."
    is LinkageError -> "Hosted AI is not available in this build."
    else -> "Something went wrong with the hosted AI provider."
}

private fun HostedAiProvider.title() = when (this) {
    HostedAiProvider.ANTHROPIC -> "Anthropic"
    HostedAiProvider.OPEN_AI -> "OpenAI"
}

/**
 * Settings › AI Assistant: save, replace or delete a hosted provider's API key
 * (Android Keystore-encrypted, never shown again) and run an explicit,
 * disclosed connection check through the shared Rust HTTPS transport.
 */
@Composable
fun HostedAiSection(workOffline: Boolean = false) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val hosted = remember { RustHostedAi(context) }
    var provider by remember { mutableStateOf(HostedAiProvider.ANTHROPIC) }
    var configured by remember { mutableStateOf<Boolean?>(null) }
    // Held in memory only: the key is never put in saved instance state.
    val keyInput = remember { TextFieldState() }
    val model = remember { TextFieldState() }
    var busy by remember { mutableStateOf(false) }
    var message by remember { mutableStateOf<String?>(null) }
    var confirmDelete by remember { mutableStateOf(false) }

    LaunchedEffect(provider) {
        configured = try {
            hosted.isKeyConfigured(provider)
        } catch (error: Exception) {
            error.rethrowIfCancelled()
            message = hostedAiErrorMessage(error)
            null
        }
    }

    fun perform(action: suspend () -> String) {
        scope.launch {
            busy = true
            message = try {
                action()
            } catch (error: Exception) {
                error.rethrowIfCancelled()
                hostedAiErrorMessage(error)
            } catch (error: LinkageError) {
                hostedAiErrorMessage(error)
            } finally {
                busy = false
            }
        }
    }

    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        GroupHeading("Hosted AI provider")
        Note(
            "Optional. Hosted models run on the provider's servers: questions and article " +
                "excerpts you send leave this device. Keys are encrypted with the Android " +
                "Keystore and are never shown again or included in backups.",
        )
        AppCard(modifier = Modifier.fillMaxWidth()) {
            HostedAiProvider.entries.forEachIndexed { index, option ->
                if (index > 0) HairlineDivider()
                Row(
                    modifier = Modifier.choiceRow(selected = provider == option, enabled = !busy) {
                        provider = option
                        message = null
                    }.padding(horizontal = CARD_INSET),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                ) {
                    RadioButton(selected = provider == option, onClick = null, colors = appRadioColors())
                    Text(option.title())
                }
            }
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            if (configured == true) {
                Icon(
                    Icons.Filled.Check,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onTertiaryContainer,
                    modifier = Modifier.size(18.dp),
                )
            }
            Text(
                when (configured) {
                    true -> "An API key is saved for ${provider.title()}."
                    false -> "No API key is saved for ${provider.title()}."
                    null -> "Checking saved key…"
                },
            )
        }
        OutlinedSecureTextField(
            state = keyInput,
            label = { Text("${provider.title()} API key") },
            textObfuscationMode = TextObfuscationMode.Hidden,
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, autoCorrectEnabled = false),
            shape = FieldShape,
            colors = appFieldColors(),
            modifier = Modifier.fillMaxWidth().typingFocus().fieldName("${provider.title()} API key")
                // The secure field draws dots but gives accessibility services
                // the key itself; give them the dots too.
                .semantics { editableText = AnnotatedString("\u2022".repeat(keyInput.text.length)) },
        )
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            InkButton(enabled = !busy && keyInput.text.isNotBlank(), onClick = {
                val entered = keyInput.text.toString()
                perform {
                    hosted.saveKey(provider, entered)
                    keyInput.clearText()
                    // Undo must not bring the saved key back.
                    keyInput.undoState.clearHistory()
                    configured = true
                    "Saved the ${provider.title()} key."
                }
            }) { Text(if (configured == true) "Replace key" else "Save key") }
            if (configured == true) {
                DangerButton(enabled = !busy, icon = Icons.Filled.Delete, onClick = { confirmDelete = true }) { Text("Delete key…") }
            }
        }
        OutlinedTextField(
            state = model,
            label = { Text("Model name") },
            lineLimits = TextFieldLineLimits.SingleLine,
            shape = FieldShape,
            colors = appFieldColors(),
            modifier = Modifier.fillMaxWidth().typingFocus().fieldName("Model name"),
        )
        PaperButton(
            enabled = !busy && !workOffline && configured == true && model.text.isNotBlank(),
            onClick = {
                val chosen = model.text.toString()
                perform {
                    val check = hosted.checkConnection(provider, chosen)
                    "Connected. The model replied: “${check.reply.take(80)}”"
                }
            },
            modifier = Modifier.fillMaxWidth(),
        ) { Text("Test connection") }
        if (workOffline) Note(WORK_OFFLINE_BLOCKS_SERVER_SETTINGS)
        Note("Test connection sends a short test message and your key to ${provider.host}.")
        message?.let { Text(it) }
    }

    if (confirmDelete) {
        val chosen = provider
        AppDialog(
            onDismissRequest = { confirmDelete = false },
            title = "Delete the ${chosen.title()} key?",
            text = "The key is removed from this device's secure storage. Questions can no " +
                "longer go to ${chosen.title()} until you enter a key again.",
            confirmButton = {
                DangerButton(icon = Icons.Filled.Delete, onClick = {
                    confirmDelete = false
                    perform {
                        hosted.deleteKey(chosen)
                        configured = false
                        "Deleted the ${chosen.title()} key."
                    }
                }) { Text("Delete") }
            },
            dismissButton = { PaperButton(onClick = { confirmDelete = false }) { Text("Cancel") } },
        )
    }
}
