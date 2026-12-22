import { describe, expect, it } from 'vitest';
import cases from '../test-data/blocklist-cases.json';
import { classify, procKb, procLock, programKb, serviceKb, startupKb } from './kb';
import type { ProcGroup, ProgramInfo, ServiceInfo, StartupEntry } from './types';

const group = (exe: string, company = ''): ProcGroup => ({
  id: exe, exe, name: exe, company, path: '', session: 1, user: 'u', procs: 1, ws: 0, private: 0, kids: [],
});
const service = (name: string, company = '', display = ''): ServiceInfo => ({
  name, display, pid: 0, running: false, start: 'auto', path: '', company, description: '',
});
const startup = (name: string, path = '', publisher = ''): StartupEntry => ({
  id: name, name, command: '', path, publisher, source: 'run', scope: 'user', location: '', enabled: true, target: name, hive: 'HKCU', approved: 'Run',
});
const program = (name: string, publisher = ''): ProgramInfo => ({
  id: name, name, publisher, version: '', size: null, date: null, source: 'win32', method: '', location: '',
});

// The same cases are checked by the Rust tests (ops.rs), so both block lists must agree
describe('block lists agree with the shared cases', () => {
  it.each(cases.lockedProcesses)('locks process %s', (exe) => {
    expect(procLock(group(exe))).not.toBeNull();
  });
  it.each(cases.unlockedProcesses)('does not lock process %s', (exe) => {
    expect(procLock(group(exe))).toBeNull();
  });
  it.each(cases.lockedServices)('locks service $name', ({ name, company }) => {
    expect(serviceKb(service(name, company)).locked).toBeDefined();
  });
  it.each(cases.unlockedServices)('does not lock service $name', ({ name, company }) => {
    expect(serviceKb(service(name, company)).locked).toBeUndefined();
  });
});

describe('procLock reasons', () => {
  it('names the reason', () => {
    expect(procLock(group('headroom.exe'))).toBe('self');
    expect(procLock(group('svchost.exe'))).toBe('svchost');
    expect(procLock(group('explorer.exe'))).toBe('shell');
    expect(procLock(group('lsass.exe'))).toBe('critical');
    expect(procLock(group('bdagent.exe'))).toBe('av');
    expect(procLock(group('anything.exe', 'Bitdefender SRL'))).toBe('av');
  });
});

describe('startup and program rules', () => {
  it('locks Windows Security and the antivirus', () => {
    expect(startupKb(startup('SecurityHealth')).locked).toBe('security');
    expect(startupKb(startup('Windows Security notification icon')).locked).toBe('security');
    expect(startupKb(startup('Bitdefender Agent')).locked).toBe('av');
    expect(startupKb(startup('Windows Defender')).locked).toBe('av');
  });
  it('warns before the anti-cheat and VPN entries', () => {
    expect(startupKb(startup('Riot Vanguard', 'C:\\Riot\\vgtray.exe')).warn).toBe('vanguard');
    expect(startupKb(startup('Appgate SDP')).warn).toBe('vpn');
  });
  it('leaves unknown entries alone', () => {
    expect(startupKb(startup('MyTool'))).toEqual({});
  });
  it('protects antivirus and Windows programs and marks shared ones', () => {
    expect(programKb(program('Bitdefender Total Security')).protected).toBe('av');
    expect(programKb(program('Microsoft Edge')).protected).toBe('windows');
    expect(programKb(program('Microsoft Visual C++ 2015-2022 Redistributable (x64)')).shared).toBe(true);
    expect(programKb(program('Microsoft .NET Runtime - 8.0.1')).shared).toBe(true);
    expect(programKb(program('Blender')).shared).toBeUndefined();
    expect(programKb(program('Blender')).protected).toBeUndefined();
  });
});

describe('process knowledge base', () => {
  it('recognizes common processes', () => {
    expect(procKb(group('msedgewebview2.exe'))).toBe('webview2');
    expect(procKb(group('vmmemWSL'))).toBe('wsl');
    expect(procKb(group('brave.exe'))).toBe('browser');
    expect(procKb(group('node.exe'))).toBe('node');
    expect(procKb(group('unknown-thing.exe'))).toBeNull();
  });
});

describe('disk map colors', () => {
  it('classifies known names', () => {
    expect(classify('docker_data.vhdx', 1, 3)).toBe('virt');
    expect(classify('pagefile.sys', 1, 1)).toBe('sys');
    expect(classify('Temp', 0, 4)).toBe('junk');
    expect(classify('node_modules', 0, 4)).toBe('junk');
    expect(classify('Riot Games', 0, 1)).toBe('games');
    expect(classify('Windows', 0, 0)).toBe('sys');
    expect(classify('Program Files', 0, 0)).toBe('apps');
    expect(classify('bob', 0, 1, 'Users')).toBe('user');
    expect(classify('anything', 2, 5)).toBe('files');
    expect(classify('random', 0, 3)).toBe('folder');
  });
});
