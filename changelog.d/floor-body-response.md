- Use a separately scaled candidate-floor probe and bounded three-dimensional body
  contact response when all supported model inputs are known.

- Bind the combined dry Titanium movement query to the selected supported player
  model, received scale and current posture. Keep the native raised candidate
  for room refusal, retain its floor cache until the next physics step, and
  preserve automatic duck/stand trials without changing the body radius.

- Keep descent active inside the support band until the cached floor clamps the
  supported dry body, including after a ceiling contact.
