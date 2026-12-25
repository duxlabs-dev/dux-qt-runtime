#include "processcore.hpp"

#include <qcontainerfwd.h>
#include <qobject.h>
#include <qprocess.h>
#include <qvariant.h>

#include "../core/common.hpp"
#include "../sandbox/program.hpp"

namespace qs::io::process {

ProcessRelay* ProcessRelay::current = nullptr; // NOLINT

void setupProcessEnvironment(
    QProcess* process,
    bool clear,
    const QVariantMap& envChanges,
    const QObject* owner
) {
	const auto& sysenv = qs::Common::INITIAL_ENVIRONMENT;
	auto env = clear ? QProcessEnvironment() : sysenv;

	for (auto& name: envChanges.keys()) {
		auto value = envChanges.value(name);
		if (!value.isValid()) continue;

		if (clear) {
			if (value.isNull()) {
				if (sysenv.contains(name)) env.insert(name, sysenv.value(name));
			} else env.insert(name, value.toString());
		} else {
			if (value.isNull()) env.remove(name);
			else env.insert(name, value.toString());
		}
	}

	if (const auto* relay = ProcessRelay::instance()) {
		if (const auto callers = relay->callers(owner); !callers.isEmpty()) {
			env.insert(qs::sandbox::CALLERS_VARIABLE, callers);
		}
	}

	process->setProcessEnvironment(env);
}

} // namespace qs::io::process
