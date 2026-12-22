- Pace movement samples, frames and jumps by eq-network's own limits instead of
  copies of them. The eq-network pin moves to d61d5d54, whose session refuses a
  jump inside the program's 1500 ms and a carried weight below its own count.
  It also offers ground dropping, alternate advancement and Bazaar searching on
  public EQEmu servers.
- A worn item whose stats can't be read no longer leaves run speed unknown while
  its weight is known. What the other items add counts, and the speed is a
  bound. An augmented item's weight is not known yet, so it still does.
