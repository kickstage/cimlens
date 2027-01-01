/**
 * What the window shares with the user interfaces of plugins that are loaded while it runs. Such a module is
 * built without a React of its own (`plugin-kit`): what it imports from `react` is taken from here, so that
 * its components and the window's are of one piece. The controls it is drawn with come from here too: their
 * styles are part of the window's stylesheet, which a plugin's module cannot add to.
 */
import * as react from "react";
import * as jsxRuntime from "react/jsx-runtime";
import * as reactDom from "react-dom";
import Dialog, { DialogBody, DialogError, DialogForm } from "./Dialog";
import { Button } from "@/components/ui/button";
import { Checkbox } from "@/components/ui/checkbox";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { NativeSelect, NativeSelectOption } from "@/components/ui/native-select";
import { Textarea } from "@/components/ui/textarea";
import { Hint } from "@/components/hint";

export const lib = { Dialog, DialogBody, DialogForm, DialogError, Button, Input, Textarea, Label, Checkbox, NativeSelect, NativeSelectOption, Hint };

(globalThis as Record<string, unknown>).__cimlens = { react, jsxRuntime, reactDom, lib };
