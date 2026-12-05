import { TestBed } from '@angular/core/testing';

import { App } from './app';

describe('App', () => {
  it('mostra o nome e avisa quando roda fora do Tauri', async () => {
    const fixture = TestBed.createComponent(App);
    await fixture.whenStable();
    const el = fixture.nativeElement as HTMLElement;
    expect(el.querySelector('.brand')?.textContent).toContain('Arauto');
    expect(el.textContent).toContain('fora do Tauri');
  });
});
