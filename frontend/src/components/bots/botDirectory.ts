import { createContext } from 'react';
import type { BotView } from '../../api/bots';

/** The active host's bots, for naming who a message came from. */
export const BotDirectoryContext = createContext<readonly BotView[]>([]);
