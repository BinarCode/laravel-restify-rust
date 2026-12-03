// The form that changes the definition and the request. The inputs are ordinary checkboxes and
// radio buttons in index.html; this reads them into the state and writes the state back.

import { COLUMNS, MODIFIERS, initialState } from './model.js';

/**
 * Wires the form. `onChange(state)` runs after every change, and once at the start.
 */
export function createControls(form, onChange) {
  let state = initialState();

  const box = (column, key) => form.elements[`${column}.${key}`];

  const write = () => {
    for (const { name } of COLUMNS) {
      const field = state.fields[name];
      box(name, 'listed').checked = field.listed;
      for (const modifier of MODIFIERS) {
        const input = box(name, modifier);
        if (!input) continue;
        input.checked = field.listed && field[modifier];
        // An unlisted column has nothing to mark.
        input.disabled = !field.listed;
      }
    }
    form.elements.authorize.value = state.authorize;
    form.elements.request.value = state.request;
  };

  const read = () => {
    for (const { name } of COLUMNS) {
      const field = state.fields[name];
      const wasListed = field.listed;
      field.listed = box(name, 'listed').checked;
      // Marks survive a column being unlisted and listed again.
      if (wasListed) for (const modifier of MODIFIERS) field[modifier] = box(name, modifier)?.checked ?? false;
    }
    state.authorize = form.elements.authorize.value;
    state.request = form.elements.request.value;
  };

  form.addEventListener('change', () => {
    read();
    write();
    onChange(state);
  });
  form.addEventListener('reset', (event) => {
    event.preventDefault();
    const { request } = state;
    state = { ...initialState(), request };
    write();
    onChange(state);
  });

  write();
  onChange(state);

}
