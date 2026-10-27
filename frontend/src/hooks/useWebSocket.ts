// ---------------------------------------------------------------------------
// WebSocket hook for the mahcode-server event multiplexer (/api/ws).
//
// - Auto-reconnects with a fixed 2s backoff after unexpected disconnects.
// - Subscribes to a target session (null = every session).
// - Dispatches incoming SystemEvent variants to registered listeners.
// - Provides sendMessage, cancelSession, and ping command helpers.
//
// ClientCommand / ServerMessage wire protocol is documented in
// `mahcode-server/src/ws.rs`.
// ---------------------------------------------------------------------------

import { useCallback, useEffect, useRef, useState } from "react"
import type { ClientCommand, ServerMessage, SessionId, SystemEvent } from "../types"

type Listener = (event: SystemEvent) => void

interface UseWebSocketOptions {
  onEvent?: Listener
  onConnect?: () => void
  onDisconnect?: () => void
}

export interface UseWebSocketReturn {
  status: "connecting" | "open" | "closed"
  sendMessage: (sessionId: SessionId, content: string) => void
  cancelSession: (sessionId: SessionId) => void
  ping: () => void
  subscribe: (sessionId: SessionId | null) => void
  /** Register a listener for live SystemEvent payloads. Returns an unsubscribe function. */
  onEvent: (listener: Listener) => () => void
}

export function useWebSocket(options: UseWebSocketOptions = {}): UseWebSocketReturn {
  const { onEvent: initialOnEvent, onConnect, onDisconnect } = options

  const wsRef = useRef<WebSocket | null>(null)
  const reconnectTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null)
  const mountedRef = useRef(true)
  const listenersRef = useRef<Set<Listener>>(new Set())
  const [status, setStatus] = useState<"connecting" | "open" | "closed">("closed")

  if (initialOnEvent) {
    listenersRef.current.add(initialOnEvent)
  }

  const wsUrl = useCallback((): string => {
    const protocol = window.location.protocol === "https:" ? "wss:" : "ws:"
    return `${protocol}//${window.location.host}/api/ws`
  }, [])

  const connect = useCallback((): void => {
    const url = wsUrl()
    const ws = new WebSocket(url)
    wsRef.current = ws
    setStatus("connecting")

    ws.onopen = (): void => {
      setStatus("open")
      if (reconnectTimerRef.current) {
        clearTimeout(reconnectTimerRef.current)
        reconnectTimerRef.current = null
      }
      onConnect?.()
    }

    ws.onmessage = (event: MessageEvent): void => {
      if (typeof event.data !== "string") {
        return
      }
      try {
        const message = JSON.parse(event.data) as ServerMessage
        switch (message.kind) {
          case "subscribed":
            break
          case "event":
            listenersRef.current.forEach((listener) => listener(message.event))
            break
          case "pong":
          case "error":
            break
        }
      } catch {
        // Malformed frames are ignored without tearing down the connection.
      }
    }

    ws.onclose = (): void => {
      wsRef.current = null
      setStatus("closed")
      onDisconnect?.()
      if (mountedRef.current) {
        reconnectTimerRef.current = setTimeout(connect, 2000)
      }
    }

    ws.onerror = (): void => {
      ws.close()
    }
  }, [wsUrl, onConnect, onDisconnect])

  useEffect((): (() => void) => {
    mountedRef.current = true
    connect()
    return (): void => {
      mountedRef.current = false
      if (reconnectTimerRef.current) {
        clearTimeout(reconnectTimerRef.current)
        reconnectTimerRef.current = null
      }
      wsRef.current?.close()
      wsRef.current = null
    }
  }, [connect])

  // The initial listener registration stays alive for the component's lifetime.
  useEffect((): (() => void) => {
    if (initialOnEvent) {
      listenersRef.current.add(initialOnEvent)
    }
    return (): void => {
      if (initialOnEvent) {
        listenersRef.current.delete(initialOnEvent)
      }
    }
  }, [initialOnEvent])

  const send = useCallback((command: ClientCommand): void => {
    const ws = wsRef.current
    if (ws?.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify(command))
    }
  }, [])

  const subscribe = useCallback(
    (sessionId: SessionId | null): void => {
      send({ command: "subscribe", session_id: sessionId })
    },
    [send],
  )

  const ping = useCallback((): void => {
    send({ command: "ping" })
  }, [send])

  const sendMessage = useCallback(
    (sessionId: SessionId, content: string): void => {
      send({ command: "send_message", session_id: sessionId, content })
    },
    [send],
  )

  const cancelSession = useCallback(
    (sessionId: SessionId): void => {
      send({ command: "cancel", session_id: sessionId })
    },
    [send],
  )

  const onEvent = useCallback((listener: Listener): (() => void) => {
    listenersRef.current.add(listener)
    return (): void => {
      listenersRef.current.delete(listener)
    }
  }, [])

  return {
    status,
    sendMessage,
    cancelSession,
    ping,
    subscribe,
    onEvent,
  }
}
