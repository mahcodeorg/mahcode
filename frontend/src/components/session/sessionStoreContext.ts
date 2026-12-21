import { createContext } from 'react';
import type { SessionStore } from '../../session/sessionStore';

export const SessionStoreContext = createContext<SessionStore | null>(null);
