/**
 * Llama Server API Client
 *
 * Communicates with the bundled llama-server (localhost:8080)
 * for local AI inference using GGUF models.
 *
 * Uses Rust-based streaming proxy to bypass CORS and enable real-time streaming.
 * The Rust stream_chat_completion command handles health-checking internally,
 * so this client only needs a lightweight readiness check before sending.
 */

import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { ChatMessage } from '../types';

export interface StreamUsageData {
  prompt_tokens: number;
  completion_tokens: number;
  total_tokens: number;
  /** Online turns: the provider's own fingerprint for the backend that
   *  answered (`system_fingerprint`), when it sent one. */
  provider_fingerprint?: string | null;
  /** Generation speed measured by the local server itself (final chunk
   *  timings); preferred over the app's wall-clock estimate. */
  tokens_per_second?: number | null;
}

export interface StreamSource {
  url: string;
  title: string;
}

export type StreamChunk =
  | { type: 'text'; content: string }
  | { type: 'usage'; data: StreamUsageData }
  | { type: 'sources'; data: StreamSource[] }
  /** The reply reached its length limit, or the context is full. */
  | { type: 'cut' }
  | { type: 'status'; content: string }
  /** Live web-search progress from a search model ("Searching the web (3)...",
   *  'Searched "..."') - status-line only, never touches loading state. */
  | { type: 'search_status'; content: string };

export class LlamaServerAPI {
  /**
   * Check if llama-server is running (port check)
   */
  async isRunning(): Promise<boolean> {
    try {
      return await invoke<boolean>('is_llama_server_running');
    } catch (error) {
      console.error('[LlamaServer] Error checking status:', error);
      return false;
    }
  }

  /**
   * Check if llama-server is ready (health endpoint — model fully loaded)
   */
  async isReady(): Promise<boolean> {
    try {
      return await invoke<boolean>('is_llama_server_ready');
    } catch (error) {
      return false;
    }
  }

  /**
   * Start llama-server with optional model
   */
  async startServer(modelFilename?: string | null): Promise<void> {
    try {
      await invoke('start_llama_server', { modelFilename });
      console.log('[LlamaServer] Server started');
    } catch (error) {
      console.error('[LlamaServer] Failed to start server:', error);
      throw error;
    }
  }

  /**
   * Stop llama-server
   */
  async stopServer(): Promise<void> {
    try {
      await invoke('stop_llama_server');
      console.log('[LlamaServer] Server stopped');
    } catch (error) {
      console.error('[LlamaServer] Failed to stop server:', error);
      throw error;
    }
  }

  /**
   * Wait for llama-server health endpoint to return OK.
   * Yields status updates so UI can show "Model loading..."
   */
  private async *waitForServerReady(maxAttempts = 60, delayMs = 1000): AsyncGenerator<string, void, undefined> {
    for (let i = 0; i < maxAttempts; i++) {
      try {
        const ready = await this.isReady();
        if (ready) {
          console.log('[LlamaServer] Server is ready (health OK)');
          return;
        }
      } catch {
        // Server not ready yet
      }

      // Only yield status (triggering orange indicator) if the server wasn't ready on the first check
      if (i % 5 === 0) {
        console.log(`[LlamaServer] Waiting for model... (${i + 1}/${maxAttempts})`);
      }

      yield 'Model loading, please wait...';
      await new Promise(resolve => setTimeout(resolve, delayMs));
    }

    console.error('[LlamaServer] Timeout after', maxAttempts, 'attempts');
    throw new Error('Model is taking too long to load. This could mean:\n• The model is too large for your system\n• The server failed to start (check terminal for errors)\n• Try restarting the app or loading from "Offline Models"');
  }

  /**
   * Chat completion with streaming via Rust proxy.
   * Uses Tauri events for real-time streaming chunks.
   * Yields structured StreamChunk objects (text, usage, or status).
   */
  async *chatCompletion(
    messages: ChatMessage[],
    systemPrompt?: string,
    _signal?: AbortSignal,
    maxTokens?: number,
    captureThinking?: boolean,
    model?: string,
    grammar?: string,
    reasoningEffort?: 'low' | 'medium' | 'high',
    /** Opaque per-conversation id: online turns send it as the provider's
     *  prompt-cache routing key so consecutive turns reuse the cached prefix. */
    conversationKey?: string,
    /** Per-AI generation overrides (only overridden fields; snake_case). */
    sampling?: { temperature?: number; top_p?: number; min_p?: number; repeat_penalty?: number },
    /** Work nobody is waiting on: it yields to the person's turns on the local server. */
    background?: boolean
  ): AsyncGenerator<StreamChunk, void, undefined> {
    const isRemote =
      !!model?.startsWith('online:') || !!model?.startsWith('external:');
    // Wait for LOCAL server health before sending (online models live on the
    // proxy, external models on the user's own server — neither has a local
    // server to wait for).
    //
    // A reply someone is waiting for, by a model we can name, does not wait
    // here: the core waits for a load on its way, and loads the model itself
    // when its engine is gone (it lost the graphics card, or crashed). This
    // wait ended after 30 seconds with "couldn't be loaded", with nobody
    // starting the engine (2027-01-01).
    if (!isRemote && model?.endsWith('.gguf') && !background) {
      if (!(await this.isReady())) yield { type: 'status', content: 'Model loading, please wait...' };
    } else if (!isRemote) {
      for await (const status of this.waitForServerReady(30, 1000)) {
        yield { type: 'status', content: status };
      }
    }

    // Generate unique request ID
    const requestId = `${Date.now()}-${Math.random().toString(36).substr(2, 9)}`;
    console.log('[LlamaServer] Starting stream with request ID:', requestId);
    const trace = (line: string) => { void import("./uiLog").then(({ uiLog }) => uiLog(`[stream ${requestId.slice(-6)}] ${line}`)).catch(() => {}); };
    trace(`start model=${model ?? "loaded"} background=${!!background} aborted=${!!_signal?.aborted}`);

    // Set up event listeners for this request
    const chunks: StreamChunk[] = [];
    let streamComplete = false;
    let streamError: string | null = null;
    // A duplicate invoke was refused by the backend (one JS call, two
    // commands - seen on a resend, 10-13). The first stream should still
    // deliver; when nothing arrives for a long while after that, the reply
    // is lost and the turn must end rather than sit "answering" forever.
    let duplicateRefusedAt: number | null = null;
    const DUPLICATE_LOST_MS = 90_000;

    const unlistenChunk = await listen(`chat-stream-${requestId}`, (event: any) => {
      const chunk = event.payload.chunk;
      if (chunk === '[DONE]') {
        streamComplete = true;
      } else {
        chunks.push({ type: 'text', content: chunk });
      }
    });

    const unlistenUsage = await listen(`chat-stream-usage-${requestId}`, (event: any) => {
      const payload = event.payload as StreamUsageData;
      chunks.push({ type: 'usage', data: payload });
    });

    const unlistenSources = await listen(`chat-stream-sources-${requestId}`, (event: any) => {
      chunks.push({ type: 'sources', data: event.payload as StreamSource[] });
    });

    const unlistenCut = await listen(`chat-stream-cut-${requestId}`, () => {
      chunks.push({ type: 'cut' });
      trace('the reply reached its length limit');
    });

    const unlistenSearch = await listen(`chat-stream-search-${requestId}`, (event: any) => {
      chunks.push({ type: 'search_status', content: event.payload.chunk });
    });

    const unlistenError = await listen(`chat-stream-error-${requestId}`, (event: any) => {
      streamError = event.payload.error;
      streamComplete = true;
      trace(`error: ${String(event.payload.error).slice(0, 160)}`);
    });

    // Stop is per reply: the caller's abort stops THIS request in the app
    // (and, for an online model, at the provider), never another one.
    const stopThisReply = () => {
      trace("stopped by the caller's signal");
      invoke('cancel_chat_completion', { requestId }).catch(err =>
        console.error('[LlamaServer] Failed to stop the stream:', err)
      );
    };
    _signal?.addEventListener('abort', stopThisReply, { once: true });

    try {
      // Convert frontend messages to backend format
      const backendMessages = messages.map(m => ({
        role: m.role,
        content: m.content
      }));

      // Stopped before it began: nothing to start.
      if (_signal?.aborted) return;

      // Start streaming via Rust command (non-blocking)
      invoke('stream_chat_completion', {
        requestId,
        messages: backendMessages,
        systemPrompt: systemPrompt || null,
        maxTokens: maxTokens || 4096,
        captureThinking: captureThinking || false,
        model: model || null,
        grammar: grammar || null,
        reasoningEffort: reasoningEffort || null,
        conversationKey: conversationKey || null,
        sampling: sampling || null,
        background: background || false,
      }).catch(err => {
        // The same invoke reached the backend twice (seen 10-13 on a resend:
        // one JS call, two commands in the same second); the backend keeps the
        // first stream and refuses the second. That refusal is not an error of
        // THIS stream - its chunks and [DONE] are still coming.
        if (String(err).includes("DUPLICATE_REQUEST")) {
          trace("a duplicate invoke was refused - the first stream goes on");
          duplicateRefusedAt = Date.now();
          return;
        }
        console.error('[LlamaServer] Stream command error:', err);
        streamError = err.toString();
        streamComplete = true;
      });

      // Yield chunks as they arrive
      let lastChunkIndex = 0;
      while (!streamComplete) {
        // Check for new chunks
        while (lastChunkIndex < chunks.length) {
          yield chunks[lastChunkIndex];
          lastChunkIndex++;
        }

        // Check for errors
        if (streamError) {
          throw new Error(streamError);
        }
        if (duplicateRefusedAt !== null && chunks.length === 0 && Date.now() - duplicateRefusedAt > DUPLICATE_LOST_MS) {
          trace("nothing arrived after the refused duplicate - the reply is lost; ending the turn");
          streamError = "The reply was lost on the way (the request reached the engine twice). Ask again.";
          throw new Error(streamError);
        }

        // Small delay to avoid busy-waiting
        await new Promise(resolve => setTimeout(resolve, 16));
      }

      // Yield any remaining chunks
      while (lastChunkIndex < chunks.length) {
        yield chunks[lastChunkIndex];
        lastChunkIndex++;
      }

      // Final error check
      if (streamError) {
        throw new Error(streamError);
      }

      console.log('[LlamaServer] Stream complete');
    } finally {
      // Clean up event listeners
      trace(`end: ${chunks.filter((c) => c.type === "text").length} text chunk(s), complete=${streamComplete}, error=${streamError ? "yes" : "no"}`);
      unlistenChunk();
      unlistenUsage();
      unlistenSources();
      unlistenCut();
      unlistenSearch();
      unlistenError();
      _signal?.removeEventListener('abort', stopThisReply);
    }
  }

  /**
   * Non-streaming chat completion
   */
  async chat(
    messages: ChatMessage[],
    systemPrompt?: string,
    _signal?: AbortSignal,
    maxTokens?: number
  ): Promise<string> {
    let fullResponse = '';

    for await (const chunk of this.chatCompletion(messages, systemPrompt, _signal, maxTokens)) {
      if (chunk.type === 'text') {
        fullResponse += chunk.content;
      }
    }

    return fullResponse;
  }
}

// Export singleton instance
export const llamaServerApi = new LlamaServerAPI();
