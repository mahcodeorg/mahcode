import { describe, expect, it } from 'vitest';
import { ApiError } from '../../api/errors';
import { automationErrorMessage, isAutomationsUnsupported } from './errors';

describe('automation errors', () => {
  it('treats 404 and 405 as an older daemon', () => {
    expect(isAutomationsUnsupported(new ApiError('404', 404))).toBe(true);
    expect(isAutomationsUnsupported(new ApiError('405', 405))).toBe(true);
    expect(isAutomationsUnsupported(new ApiError('400', 400))).toBe(false);
    expect(isAutomationsUnsupported(new Error('x'))).toBe(false);
  });

  it('prefers the server message', () => {
    expect(automationErrorMessage(new ApiError('400 bad', 400, 'invalid_schedule', 'Bad cron'))).toBe('Bad cron');
    expect(automationErrorMessage(new ApiError('404', 404))).toBe('This automation no longer exists');
    expect(automationErrorMessage(new Error('offline'))).toBe('offline');
  });
});
