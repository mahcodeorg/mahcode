import { createContext, useContext } from 'react';
import type { ModelInfo } from '../../api/types';

/** Model catalog for sidebar rows (context window lookup); empty when not provided. */
export const SessionModelsContext = createContext<readonly ModelInfo[]>([]);

export function useSessionModels(): readonly ModelInfo[] {
  return useContext(SessionModelsContext);
}
