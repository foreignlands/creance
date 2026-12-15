import { expect, test } from 'vitest';
import { resumeFirstRun, stepAfterProxy } from './resume';

test('a new profile starts at welcome', () => {
  expect(resumeFirstRun({ selected: '', setup_completed: false })).toBe('welcome');
});

test('a persisted selection alone never skips network verification on reload', () => {
  expect(resumeFirstRun({ selected: 'picked', setup_completed: false })).toBe('proxy');
  expect(resumeFirstRun({ selected: 'picked', setup_completed: true })).toBe('proxy');
});

test('a created environment resumes at proxy even without a selected node', () => {
  expect(resumeFirstRun({ selected: '', setup_completed: true })).toBe('proxy');
});

test('an existing environment is not sent back to creation', () => {
  expect(stepAfterProxy(false)).toBe('setup');
  expect(stepAfterProxy(true)).toBe('up');
});
