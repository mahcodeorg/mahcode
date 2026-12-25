import { createContext } from 'react';

/** Downloads a stored file of a sent message (provided by SessionView). */
export const FileDownloadContext = createContext<((sessionId: string, name: string) => Promise<Blob>) | null>(null);
