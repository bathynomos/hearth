#include "bathynomos-language/language.h"

#include <QtCore/QCoreApplication>
#include <QtCore/QLocale>
#include <QtCore/QTranslator>

namespace bathynomos::language {

::rust::Vec<::rust::String> languages()
{
    ::rust::Vec<::rust::String> languages;
    for (const QString &language : QLocale::system().uiLanguages()) {
        languages.push_back(language.toStdString());
    }
    return languages;
}

::rust::String writtenLanguage(::rust::Str locale)
{
    const QLocale written(QString::fromUtf8(locale.data(), static_cast<qsizetype>(locale.size())));
    return (QLocale::languageToCode(written.language()) + u'-'
            + QLocale::scriptToCode(written.script()))
        .toStdString();
}

void installTranslation(::rust::Slice<const std::uint8_t> translation)
{
    auto *translator = new QTranslator(qApp);
    if (translator->load(translation.data(), static_cast<int>(translation.size()))) {
        QCoreApplication::installTranslator(translator);
    }
}

} // namespace bathynomos::language
