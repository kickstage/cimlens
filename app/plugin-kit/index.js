// What a plugin's user interface takes from the window it runs in: the frame every dialog stands in, and the controls.
const take = (name) => (props) => globalThis.__cimlens.react.createElement(globalThis.__cimlens.lib[name], props);

export const Dialog = take("Dialog");
export const DialogBody = take("DialogBody");
export const DialogForm = take("DialogForm");
export const DialogError = take("DialogError");
export const Button = take("Button");
export const Input = take("Input");
export const Textarea = take("Textarea");
export const Label = take("Label");
export const Checkbox = take("Checkbox");
export const NativeSelect = take("NativeSelect");
export const NativeSelectOption = take("NativeSelectOption");
export const Hint = take("Hint");
