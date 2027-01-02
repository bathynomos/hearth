#pragma once

#include <cstdint>

#include "rust/cxx.h"

namespace bathynomos::language {

// The languages that the system prefers, the first the best, as BCP 47 writes them.
::rust::Vec<::rust::String> languages();

// The language and the script of a locale, without its country.
::rust::String writtenLanguage(::rust::Str locale);

// Has the application speak a translation, whose data must outlive it.
void installTranslation(::rust::Slice<const std::uint8_t> translation);

} // namespace bathynomos::language
